//! Heart rate from a Bluetooth LE chest strap or watch that offers the standard Heart Rate service.
//!
//! The bpm goes to the server (the panel's heart card) and, when the wearer wants, to avatar
//! parameters. Avatars made for other heart rate tools use different names, so Nyamote writes the
//! common ones and the engine keeps only those the avatar has.

use std::time::Duration;

use nyamote_protocol::Value;
use tokio::sync::mpsc;

use super::{Event, HrShow};

/// Heart Rate service and its measurement characteristic (Bluetooth SIG assigned numbers).
pub const HR_SERVICE: u16 = 0x180D;
pub const HR_MEASUREMENT: u16 = 0x2A37;
/// The heart card and `HRPercent` use this as the top of the range.
const MAX_BPM: f32 = 200.0;

/// Parse a Heart Rate Measurement value: flags byte, then the rate as u8 or little-endian u16.
pub fn parse_measurement(data: &[u8]) -> Option<u16> {
    let flags = *data.first()?;
    let bpm = if flags & 1 == 0 { u16::from(*data.get(1)?) } else { u16::from_le_bytes([*data.get(1)?, *data.get(2)?]) };
    (bpm > 0).then_some(bpm)
}

/// Values for avatar parameters, by the names other heart rate tools use. `beat` flips on every
/// reading. With `None` the "connected" flags go false and the rest is left alone.
pub fn avatar_values(bpm: Option<u16>, beat: bool) -> Vec<(&'static str, Value)> {
    let Some(bpm) = bpm else {
        return vec![
            ("isHRConnected", Value::Bool(false)),
            ("isHRActive", Value::Bool(false)),
            ("VRCOSC/Heartrate/Connected", Value::Bool(false)),
            ("VRCOSC/Heartrate/Enabled", Value::Bool(false)),
            ("hr_connected", Value::Bool(false)),
        ];
    };
    let b = i32::from(bpm);
    let digit = |n: i32| Value::Int(n % 10);
    let frac = (f32::from(bpm) / MAX_BPM).clamp(0.0, 1.0);
    // Avatars made for Pulsoid read 0–255 back out of the float.
    let byte = (f32::from(bpm) / 255.0).clamp(0.0, 1.0);
    let whole = Value::Int(b.min(255));
    vec![
        // HRtoVRChat style
        ("HR", Value::Int(b.min(255))),
        ("onesHR", digit(b)),
        ("tensHR", digit(b / 10)),
        ("hundredsHR", digit(b / 100)),
        ("isHRConnected", Value::Bool(true)),
        ("isHRActive", Value::Bool(true)),
        ("isHRBeat", Value::Bool(beat)),
        ("HRPercent", Value::Float(frac)),
        ("FullHRPercent", Value::Float(frac * 2.0 - 1.0)),
        // Pulsoid style
        ("HeartRateInt", Value::Int(b.min(255))),
        ("HeartRate3", Value::Int(b.min(255))),
        ("Heartrate3", whole),
        ("HeartRateFloat", Value::Float(byte * 2.0 - 1.0)),
        ("Heartrate", Value::Float(byte * 2.0 - 1.0)),
        ("HeartRateFloat01", Value::Float(byte)),
        ("HeartRate2", Value::Float(byte)),
        ("Heartrate2", Value::Float(byte)),
        ("HeartBeatToggle", Value::Bool(beat)),
        // Other tools for watches and straps
        ("HeartRate", whole),
        ("heartRate", whole),
        ("floatHR", Value::Float(byte * 2.0 - 1.0)),
        // The time between two beats, worked out from the rate.
        ("RRInterval", Value::Int(60_000 / b.max(1))),
        ("hr_connected", Value::Bool(true)),
        ("hr_percent", Value::Float(frac)),
        // VRCOSC style
        ("VRCOSC/Heartrate/Connected", Value::Bool(true)),
        ("VRCOSC/Heartrate/Enabled", Value::Bool(true)),
        ("VRCOSC/Heartrate/Beat", Value::Bool(beat)),
        ("VRCOSC/Heartrate/Value", Value::Int(b.min(255))),
        ("VRCOSC/Heartrate/Average", whole),
        ("VRCOSC/Heartrate/Normalised", Value::Float(frac)),
        ("VRCOSC/Heartrate/Units", digit(b)),
        ("VRCOSC/Heartrate/Tens", digit(b / 10)),
        ("VRCOSC/Heartrate/Hundreds", digit(b / 100)),
    ]
}

/// The value of one of the wearer's own parameters. With `None` (the monitor went away) only
/// [`HrShow::Connected`] changes; the rest keep their last value.
pub fn custom_value(show: HrShow, bpm: Option<u16>, beat: bool) -> Option<Value> {
    let Some(bpm) = bpm else {
        return (show == HrShow::Connected).then_some(Value::Bool(false));
    };
    let b = i32::from(bpm);
    let frac = (f32::from(bpm) / MAX_BPM).clamp(0.0, 1.0);
    Some(match show {
        HrShow::Bpm => Value::Int(b.min(255)),
        HrShow::Ones => Value::Int(b % 10),
        HrShow::Tens => Value::Int(b / 10 % 10),
        HrShow::Hundreds => Value::Int(b / 100 % 10),
        HrShow::Percent => Value::Float(frac),
        HrShow::Signed => Value::Float(frac * 2.0 - 1.0),
        HrShow::Beat => Value::Bool(beat),
        HrShow::Connected => Value::Bool(true),
    })
}

/// Keeps a monitor connected and sends [`Event::HeartRate`]. Runs until the receiver is dropped.
pub async fn watch(device: String, tx: mpsc::UnboundedSender<Event>) {
    loop {
        if let Err(e) = ble::run(&device, &tx).await {
            tracing::debug!("heart rate monitor: {e:#}");
        }
        if tx.send(Event::HeartRate(None)).is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

mod ble {
    use anyhow::{anyhow, Context, Result};
    use btleplug::api::{bleuuid::uuid_from_u16, Central, Manager as _, Peripheral as _, ScanFilter};
    use btleplug::platform::Manager;
    use futures_util::StreamExt;
    use tokio::sync::mpsc;

    use super::{parse_measurement, Event, HR_MEASUREMENT, HR_SERVICE};

    pub async fn run(device: &str, tx: &mpsc::UnboundedSender<Event>) -> Result<()> {
        let manager = Manager::new().await?;
        let adapter = manager.adapters().await?.into_iter().next().ok_or_else(|| anyhow!("no Bluetooth adapter"))?;
        let service = uuid_from_u16(HR_SERVICE);
        adapter.start_scan(ScanFilter { services: vec![service] }).await?;
        let want = device.to_lowercase();
        let found = 'find: loop {
            for p in adapter.peripherals().await? {
                let props = p.properties().await?.unwrap_or_default();
                let name = props.local_name.unwrap_or_default();
                if props.services.contains(&service) && (want.is_empty() || name.to_lowercase().contains(&want)) {
                    break 'find p;
                }
            }
            if tx.is_closed() {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        };
        let _ = adapter.stop_scan().await;
        found.connect().await.context("connect")?;
        found.discover_services().await?;
        let ch = found
            .characteristics()
            .into_iter()
            .find(|c| c.uuid == uuid_from_u16(HR_MEASUREMENT))
            .ok_or_else(|| anyhow!("no heart rate characteristic"))?;
        found.subscribe(&ch).await?;
        let mut stream = found.notifications().await?;
        while let Some(n) = stream.next().await {
            if n.uuid == ch.uuid {
                if let Some(bpm) = parse_measurement(&n.value) {
                    if tx.send(Event::HeartRate(Some(bpm))).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = found.disconnect().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_values() {
        let v = |show| custom_value(show, Some(187), true);
        assert_eq!(v(HrShow::Bpm), Some(Value::Int(187)));
        assert_eq!((v(HrShow::Ones), v(HrShow::Tens), v(HrShow::Hundreds)), (Some(Value::Int(7)), Some(Value::Int(8)), Some(Value::Int(1))));
        assert_eq!(v(HrShow::Beat), Some(Value::Bool(true)));
        assert_eq!(custom_value(HrShow::Percent, Some(300), false), Some(Value::Float(1.0)));
        assert_eq!(custom_value(HrShow::Signed, Some(100), false), Some(Value::Float(0.0)));
        assert_eq!(custom_value(HrShow::Bpm, Some(400), false), Some(Value::Int(255)));
        assert_eq!(custom_value(HrShow::Bpm, None, false), None);
        assert_eq!(custom_value(HrShow::Connected, None, false), Some(Value::Bool(false)));
    }

    #[test]
    fn parses_both_widths() {
        assert_eq!(parse_measurement(&[0x00, 72]), Some(72));
        assert_eq!(parse_measurement(&[0x01, 0x2C, 0x01]), Some(300));
        assert_eq!(parse_measurement(&[0x16, 64, 0x10, 0x03]), Some(64), "RR intervals after the rate are ignored");
        assert_eq!(parse_measurement(&[0x01, 0x2C]), None);
        assert_eq!(parse_measurement(&[0x00, 0]), None);
        assert_eq!(parse_measurement(&[]), None);
    }

    #[test]
    fn digits_and_ranges() {
        let v: std::collections::BTreeMap<_, _> = avatar_values(Some(123), true).into_iter().collect();
        assert_eq!(v["onesHR"], Value::Int(3));
        assert_eq!(v["tensHR"], Value::Int(2));
        assert_eq!(v["hundredsHR"], Value::Int(1));
        assert_eq!(v["VRCOSC/Heartrate/Tens"], Value::Int(2));
        assert_eq!(v["isHRBeat"], Value::Bool(true));
        assert_eq!(v["RRInterval"], Value::Int(487));
        for (name, _) in avatar_values(Some(123), true) {
            let known = nyamote_protocol::rules::INTEGRATION_PARAMS.contains(&name) || name.starts_with("VRCOSC/");
            assert!(known, "{name} must stay out of looks and random");
        }
        let float = |bpm| {
            let v: std::collections::BTreeMap<_, _> = avatar_values(Some(bpm), true).into_iter().collect();
            (v["HeartRateFloat"], v["HeartRateFloat01"])
        };
        assert_eq!(float(255), (Value::Float(1.0), Value::Float(1.0)));
        assert_eq!(float(51), (Value::Float(51.0 / 255.0 * 2.0 - 1.0), Value::Float(0.2)), "0–255, as Pulsoid's avatars read it");
        assert!(avatar_values(None, false).iter().all(|(_, v)| *v == Value::Bool(false)));
    }
}
