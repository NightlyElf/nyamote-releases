// The longer description of every option, and the box that shows it when you point at the option or reach it with the
// keyboard. An option is found by the name on its row, so the code that draws it needs nothing extra. Once it has a text
// here, its short line leaves the page. What must stay in sight is marked with stay() in app.js.
'use strict';

/** Page (an integration, or a tab), then "Row", or "Card > Row" where a name means something else in each card.
 *  One to three plain sentences: what it does, when, and what a number means. A function for numbers that can change.
 *  Then, each on a line of its own with a picture in front: warn (it can go wrong or reach a real device), mic (who is listened
 *  to), seen (who can see it), needs (what it can't do without) and safe (a limit that always holds). */
const HELP = {
  height: {
    'Height': 'Makes your avatar grow or shrink, one step at a time. Use the buttons here, your voice, or whatever you let change your size. It never goes past your Smallest and Biggest.',
    'Smallest': 'You never get smaller than this. A step that would end below it does nothing.',
    'Biggest': 'You never get bigger than this. A step that would end above it does nothing.',
    'Change by': 'What one step is counted in. Percent feels the same at every size, centimetres and metres always add the same length.',
    'Amount': 'How much one step changes you. Step, further down, shows where the next one takes you, both ways.',
    'Growth': () => (status?.integrations?.height?.jackal ? 'How long Jackal Scaling takes for one step. Once it has started, it can\'t be stopped on the way.'
      : 'How a step happens. Instant changes your size at once, Slow takes a while. The opposite command turns it around on the way.'),
    'Takes': 'How many seconds one slow step lasts, up to an hour.',
    'Height now': 'How tall your avatar is now, as VRChat tells it.',
    'Step': 'How tall you would be after one step: smaller on the left, your height now in the middle, bigger on the right.',
    'Try it': 'Takes one step now, in VRChat.',
    'Growth spurts': 'You grow in pulses with a short rest after each, instead of smoothly. You end at the same height. Shrinking stays smooth.',
    'Vest': 'Your haptic vest squeezes with every pulse while you grow.',
    'Stages': 'Changes your avatar by itself once you pass a line: a height, heart rate, arousal or sweat. Use it for bigger clothes, for example. It goes back when you pass the line the other way.',
    'Stages > Goes by': 'What the line is measured in. Arousal comes from Z Arousal, or from how close you are in a session.',
    'Stages > Does': 'Change a control sets one thing on your avatar. Use a preset puts on a whole look.',
    'Stages > Control': 'The part of your avatar this stage changes. Viewers can\'t change it while the stage holds it.',
    'Stages > Set to': 'What the control becomes while you are past the line. After that it goes back to what you had.',
    'Stages > Preset': 'The look you get when you pass the line.',
    'Stages > After': 'The look you get when you go back past the line. A preset can\'t undo itself, so pick one here if you want that.',
    'Shrink back': 'When Kinks or your stream made you grow, you slowly return to the height from before. If you pick another height yourself, you keep that one.',
    'Shrink back > After': 'How long you stay big. The time starts again each time something makes you grow.',
    'Shrink back > It takes': 'How long the way back to your own height takes.',
    'Change it with your voice': 'Say "Bigger" or "Smaller" in VRChat to take a step.',
    'Voice control': 'Say "Bigger" or "Smaller" to take a step. Each one is checked a second time, so it takes about a second and normal talk rarely counts.\nmic: Your microphone is on while VRChat runs, also when you are muted there.',
    'People close to me can say it': 'Friends next to you can change your size by saying "Bigger" or "Smaller". VRChat doesn\'t tell who is near, so Loudness decides.\nmic: Listens to everyone you can hear in VRChat.',
    'Loudness': 'How loud another voice has to be to count. With a higher number only people right next to you count. Loud music can count too.',
    'With your voice > Status': 'If Nyamote is listening for "Bigger" and "Smaller" now, and if not, why.',
    'Last heard': 'The last command it understood, who said it, and why nothing happened if it didn\'t work.',
    'Not understood?': 'Opens a short lesson: you say the word three times and Nyamote learns how it sounds from you.',
  },
  speech: {
    'Speech recognition': 'Lets other parts of Nyamote react to what you say. By itself it opens no microphone: each use has its own switch below.\nsafe: The sound is never saved or sent.',
    'Language': 'The language you speak in VRChat. Each language is its own download.',
    'Second language': 'For people who switch between two languages. It counts only when the first one understood nothing, and needs about twice the memory.',
    'Microphone': 'The microphone that everything here listens to. Default is the one Windows uses. If yours gets unplugged, the default one takes over until it is back.',
    'Language pack': 'The download that understands your language. It works without internet after that.',
    'Use it for > Height': 'Say "Bigger" or "Smaller" to change your size. How much, and who may say it, is set in Height.',
    'Live captions': 'Writes what you say in VRChat\'s chatbox as you talk, so that deaf friends can read along.\nseen: Everyone near you can read every word.',
    'In use': 'Which parts have your microphone open at this moment.',
    'Better captions': 'Uses a bigger speech model for live captions, with far fewer wrong words, also when others talk near you. It knows 25 languages by itself, so Language doesn\'t matter for it.',
    'Download': 'If the bigger speech model is on this PC yet.',
    'Cumming (NSFW)': 'Listens for phrases like "I\'m cumming" while someone is in you or you are in them, and uses them for what you turn on below.',
    'Cumming (NSFW) > Status': 'If it is listening now, and if not, why.',
    'For SPS stats': 'When you say it, your SPS stats count that you finished.',
    'For Pregnancy': 'When you say it, it counts as one try at getting your partner pregnant.',
    'For Cum effect': 'When you say it, the cum effect on your avatar starts.',
    'My microphone': 'Your own voice counts too, not only what comes out of VRChat.\nmic: Your microphone is on while it listens.',
    'While inside someone': 'Starts listening when your plug is in someone, and stops 15 seconds after you pull out.\nmic: Listens to everyone you can hear during that time.',
    'My voice counts': 'Only what you say yourself while your plug is in someone counts as finishing. What others say is listed below, but never counts.',
    'These count': 'Your own phrases that mean you finish.',
    'These mean they are close': 'Phrases that only say someone is close. They are listed, and never count as finishing.',
    'Phrase': 'The phrase you want to teach. The list has everything Nyamote listens for now.',
    'Learned': 'What Nyamote wrote down when you taught it, and the phrase it now stands for.',
    'Teach it': 'For a phrase that it often misses. Press Teach and say it three times, and it learns how it sounds from you.\nsafe: Only the words are kept, on this PC.',
  },
  streaming: {
    'Streaming': 'Tips, follows, subs and chat commands on your stream start what you set up: presets, toys, growing and more. It all runs on this PC. Nothing starts until you press Start on the Streaming page.',
  },
  music: {
    'Media Detection': 'Reads which song plays on this PC and shows it on the Now playing card of your panels. No login needed.',
    'Include Spotify': 'Also shows what you play in the Spotify app. Turn it off to keep that to yourself.',
    'Include Browsers': 'Also shows what plays in your browser.\nseen: That can be any video or website with sound.',
    'Playing': 'The song Nyamote sees now. This is what your panels show.',
  },
  heart_rate: {
    'Heart Rate': 'Reads your pulse and shows it on your panels and your avatar. Kinks, Sweat, Robot support and your stream can use it too.',
    'Source': 'Where your pulse comes from. Bluetooth reads a strap or watch directly. Pulsoid and HypeRate need their own app and a key.',
    'Device name': 'The name of your strap or watch. With more than one around, type it here so Nyamote takes yours. Empty takes the first one it finds.',
    'Device ID': 'The ID that the HypeRate app shows you.',
    'Send to avatar': 'Writes your pulse to the names that most heart rate avatars use, such as those made for HRtoVRChat, Pulsoid and VRCOSC.',
    'Your own parameters': 'For an avatar with names of its own. Pick a parameter and what it gets: your pulse, one digit of it, a percent or the beat.',
    'Heart rate': 'Your pulse at this moment.',
  },
  xsoverlay: {
    'XSOverlay': 'Shows Nyamote\'s notifications inside VR, through XSOverlay. Pick below which ones you want. Warnings always show.',
    'See if it works': 'Sends a test notification to XSOverlay now.',
    'Wrist page': 'A small page you can pin to your wrist in VR. It has the sharing switch, your presets and the people who want to join.',
    'Join requests': 'Tells you when someone asks to use your panel, so you can answer them.',
    'Visitors': 'Tells you when someone opens one of your panels.',
    'Pregnancy': 'Tells you that you are pregnant, when you reach week 12 and 28, when labor starts and when you gave birth.',
    'Kicks': 'Tells you each time the belly moves. That can be often late in a pregnancy.',
    'Cumming': 'Tells you when Nyamote heard a phrase and counted it, or why it didn\'t count.',
    'SPS stats': 'After a session: how many thrusts, how long it took and which records you broke.',
    'Vore': 'Tells you when someone is eaten, let out or digested, and when a viewer asks to be eaten.',
    'Kinks': 'Tells you what viewers do on your Kinks card, such as commands, rewards and locking you up.',
    'Shocks': 'Tells you when a viewer used your shocker, and how: vibrate, beep or shock, how strong and how long.',
    'Toys': 'Tells you when a toy connects or drops out, and when a viewer starts using it.',
    'E-stim': 'Tells you when the box connects or drops out, when its battery is low, and when a viewer starts using it.',
    'Haptic vest': 'Tells you when the vest connects or drops out, and when a viewer starts touching it.',
    'Locks': 'Tells you when a viewer changed the time on your Chaster or Emlalock lock.',
    'Heart rate': 'Tells you when your heart rate monitor connects or is lost.',
    'Music': 'Shows the title each time a new song starts.',
    'Sleep': 'Tells you when Nyamote sees you as asleep or awake. It comes without a sound.',
    'Leash': 'Tells you when someone grabs and pulls your leash.',
    'Counters': 'Tells you when your headpats, boops or thrusts reach 10, 25, 50, 100 and then every 100.',
  },
  sleep: {
    'Oyasumi Sleep': 'Follows the sleep mode of OyasumiVR. When you fall asleep there, Nyamote does what you pick below.',
    'Show on panels': 'Viewers see on your panels if you are awake or asleep.',
    'When asleep': 'What happens once you are asleep. Stop sharing closes your panels to viewers, Use a preset puts on a look.',
    'Preset': 'The look you get when you fall asleep. Each avatar has its own pick.',
    'Resume on wake': 'Sharing starts again by itself when you wake up, if it stopped because you fell asleep.',
    'Oyasumi\'s Status': 'What OyasumiVR says now.',
  },
  leash: {
    'OSCLeash': 'When someone pulls the leash on your avatar, you walk that way by yourself. If the OSCLeash app is open, that one walks you and Nyamote waits.',
    'Top speed': 'How fast you walk with the leash pulled all the way. 100% is VRChat\'s full walking speed.',
    'Slack': 'How far the leash can stretch before you start to walk. Higher gives you more room.',
    'Run past': 'You run once the leash stretches further than this. At 100% you never run.',
    'Status': 'If someone holds your leash now, and how hard they pull.',
    'Leash': 'The leash on your avatar. Automatic finds it by its name. Pick one if you have several, or yours is called something else.',
  },
  chatbox: {
    'Chatbox': 'Lets Nyamote write in the box over your head in VRChat. It shows one line at a time, and none in Safety mode.\nseen: Everyone near you can read it.\nsafe: Viewers can never write in it.',
    'Live captions': 'Writes what you say as you talk, so that deaf friends can read along.\nseen: Everyone near you can read every word.\nsafe: Other people\'s voices are never written.',
    'Also while muted': 'Writes what you say even while you are muted in VRChat, for when you want to be read but not heard.\nmic: Your microphone stays on when you mute in VRChat.',
    'Status': 'If captions are being written now, and if not, why.',
    'Shows now': 'The line that is over your head at this moment.',
    'Changes': 'Writes for 10 seconds what viewers just changed, by the names you gave those controls. NSFW names are left out.',
    'SPS stats': 'Writes your numbers during a session and clears them 30 seconds after the last touch.',
    'SPS stats > Text': 'Your own line for a session. Words in {brackets} become your numbers.',
    'Vore': 'Writes a line while someone is inside you, or while you are inside someone.',
    'Vore > Text': 'Your own line while someone is inside you. Words in {brackets} become your numbers.',
    'Inside someone': 'Your own line while you are the one who got eaten.',
    'Events': 'Writes a line when something happens: a kick, labor, the birth, or the answer if you are pregnant. Kicks once a minute at most.',
    'Week': 'Writes your own line about how far along you are, every now and then.',
    'Every': 'How many minutes pass between two of these lines.',
    'Pregnancy > Text': 'Your own line about the pregnancy. Words in {brackets} become your numbers.',
  },
  counters: {
    'Headpats': 'Counts every headpat that the sensor on your avatar feels, and shows the number on your panels.',
    'Boops': 'Counts every boop on your nose that the sensor on your avatar feels, and shows the number on your panels.',
    'Counted': 'How many so far.',
    'Parameter': 'The sensor that counts. Automatic finds it by its name. Pick another one if it finds the wrong one or none.',
  },
  vest: {
    'Haptic vest': 'Viewers can touch you through your vest, on panels that have the Haptic vest switch on. You feel where and how strong they touch.',
    'Vest': 'Which vest you have.\nneeds: Needs bHaptics Player on this PC, which also does the touches from VRChat by itself, or the OWO app.\nwarn: OWO uses electric pulses. Calibrate it in its app first.',
    'Address': 'The network address of the OWO app. Leave it empty and Nyamote looks for it. Type it only if it isn\'t found.',
    'Max strength': 'safe: Nothing you feel ever gets stronger than this, from viewers or from below.',
    'Status': 'If your vest is connected now.',
    'A short touch on your chest': 'Sends one light touch to your vest, to check that it works.',
    'Kicks': 'You feel the baby kick and contractions in your belly.',
    'My heartbeat': 'You feel your own heartbeat on your chest, as fast as your real pulse.',
    'Avatar touches': 'For an OWO vest. After you turn it on, pick below what you want to feel.\nwarn: Electric pulses, at any moment. Anyone near you can set them off.',
    'Headpats and boops': 'You feel a touch on your shoulders and chest when someone pats or boops you.',
    'SPS depth': 'You feel it low in your belly while someone is in you, stronger the deeper they are.',
    'Close to finishing': 'You feel heavy pulses low down when you are close, from about 80% on.',
    'Vore struggles': 'You feel it in your belly when someone inside you struggles.',
    'Hugs': 'You feel a soft squeeze around your chest when someone with Nyamote\'s avatar parts hugs you.',
    'Kinks': 'You feel what happens on your Kinks card: pumps where you swell, a pat for a treat, and a squeeze when you get locked up.',
  },
  robot: {
    'Robot support': 'The lights on your robot avatar follow what happens to you. Your own light and color come back after. Viewers can\'t move them meanwhile.',
    'Light': 'The slider for how bright your avatar glows. Automatic finds it by its name.',
    'Color': 'The slider for the color of the lights. Automatic finds it by its name.',
    'Heart rate': 'The lights pulse with every beat of your heart. Above 120 they take every second beat, so it never flashes fast.',
    'Toys': 'The lights get brighter as viewers turn up your toy.',
    'SPS depth': 'The lights get brighter the deeper someone is.',
    'Arousal': 'The lights get brighter as you get closer, by the level of Z Arousal.',
    'Viewers': 'The lights blink shortly when someone changes something on your panel, once a second at most.',
    'Color too': 'The color also drifts away from your own as you heat up, and comes back after.',
    'Robot words': 'On a robot, your pregnancy talks like a machine: "Compiling", "Unit deployed". Only here, in VR and in the chatbox, not on your panels.',
    'Species': 'Nyamote can\'t tell if this avatar is a robot. Pick Robot on the Body page and the lights work here too.',
  },
  sweat: {
    'Sweat': 'Your avatar sweats when you do. It builds up over a minute or two and dries slowly. The strongest reason below counts. Made for RealSweat, but any sweat slider works.',
    'Now': 'How much your avatar sweats now.',
    'Most': 'You never sweat more than this, whatever the reason.',
    'Replace Auto': 'RealSweat has its own automatic mode, and that one wins. Turn this on to let Nyamote do it instead. Auto comes back after.',
    'Slider': 'The sweat slider on your avatar. Automatic finds RealSweat. Pick one for any other system.',
    'Sweat from > Heart rate': 'Starts at 95 beats a minute, and you are soaked at 175.',
    'Growing': 'You sweat while you grow, and while you are 3 metres or taller.',
    'Arousal': 'You sweat more as you get closer, by the level of Z Arousal.',
    'SPS pace': 'You sweat more the faster it goes during a session.',
    'Heat': 'You sweat while you are in heat or rut, from Kinks.',
    'Tickling': 'You sweat while someone tickles your feet, from Foot play in Kinks.',
  },
  nearby: {
    'Avatar Comms': 'Your avatar and the avatars around you tell each other things, such as who got eaten or who finished. Pick below which ones.\nneeds: Needs "Talk to other avatars" from our Unity package, on both avatars.',
    'Share panels and partner up': 'For two people who stand close in VRChat. One presses a button, both say yes, and nobody has to send a link.',
    'Share my panel': 'Offers your primary panel to whoever stands close, for one minute. It opens for one person, for up to 12 hours, or until you kick them.',
    'Partner up': 'Asks whoever stands close to be your partner. You become friends, can open each other\'s primary panel, and can be linked below.\nseen: They see your Nyamote name.',
    'Auto share > Partner up': 'While Auto share is on, you become partners with people who have it on too, without being asked each time.',
    'Linked now': 'Partners whose avatars are close are linked, and both get a crystal above the head. While you are linked, the options below work.',
    'Unlink when far': 'The link ends when your avatars didn\'t hear each other for 90 seconds. Without it, it lasts until one of you leaves the world.',
    'Heat spreads': 'When your linked partner is in heat or rut, your arousal climbs too, up to half. More partners in heat make it climb further. Yours does the same to them.',
    'Finishing together': 'When you and a linked partner finish within 10 seconds of each other, it counts for both and shows on your Stats page.',
    'Headpats by name': 'The headpat counter remembers which linked partner patted you, and shows the five who did it most.',
    'Auto share': 'You share with people around you who have this on too, without pressing a button each time. You get a notice for each one. It is also a switch in your avatar\'s menu.\nwarn: People get in without asking each time.',
    'Auto share > With': 'Who can get it. By itself only your friends on Nyamote.\nwarn: Anyone close by can be a stranger.',
    'My panel': 'You get each other\'s primary panel by yourselves. Theirs waits under Panels you got.',
    'Panels you got': 'The last 8 panels that people around you shared with you. Open takes you there.',
    'Toy patterns': 'You play one of your saved patterns on the toys of someone close, from your avatar\'s menu. They can do the same with yours.\nsafe: Only friends you allow on the website reach your toys.',
    'Stop after': 'A pattern that someone plays on your toys ends after this time, even if they don\'t stop it.',
    'Kinks': 'You can milk, treat or command whoever stands close, and they can do it to you. Each counts only if they have that kink open to everyone.\nsafe: It never moves your devices.',
    'Drink the milk': 'When you milk a linked partner, you drink it: it counts as swallowed on your Body page. Both of you see the amount.',
    'Vore': 'When you eat someone, their Nyamote knows they are inside you, how far digestion is, and when they are out. It works the other way around too.',
    'Digest me': 'If whoever ate you has digestion on, it goes on until you are gone. Without this you just get out at the end.',
    'Finishing inside': 'When you finish in someone, their Nyamote hears how much it was and your species. It counts for their stats and pregnancy, and theirs for yours.',
    'Share pregnancies': 'When one of you gets the other pregnant, both see the same result, week and birth, also when you are apart or offline.\nseen: It goes through our server until the birth.',
    'Share pregnancies > With': 'With whom a pregnancy can be shared. It has to fit for both of you.',
    'Tell my name': 'Your avatar says a number made from your VRChat name, so the other one knows who ate them or who it was. Nyamote needs to see you in their instance to read it.\nseen: Anyone close with a matching avatar could read it.',
    'Belly touches': 'When someone with our avatar parts puts a hand on your belly, the baby gives a small kick, from week 16 on.',
  },
  openshock: {
    'OpenShock': 'Viewers can use the shockers from your OpenShock account, on panels with the Shockers switch on. Each shocker has its own limits below.\nsafe: Your token stays on this PC.',
    'Server': 'The address of OpenShock. Change it only if you run your own server.',
    'Allow shock': 'Lets viewers shock, too. While it is off they can only vibrate and beep.\nwarn: These are real shocks.',
    'Max strength': 'safe: Nothing is ever stronger than this on this shocker, whoever sends it.',
    'Max length': 'One press never lasts longer than this.',
    'Cooldown': 'How long viewers have to wait between two presses.',
  },
  pishock: {
    'PiShock': 'Viewers can use your PiShock shockers, on panels with the Shockers switch on. Each shocker has its own limits below.\nsafe: Your API key and share codes stay on this PC.',
    'Username': 'Your name on pishock.com.',
    'Add a shocker': 'Adds one of your shockers by its share code. You make that code on the PiShock website.',
    'Allow shock': 'Lets viewers shock, too. While it is off they can only vibrate and beep.\nwarn: These are real shocks.',
    'Max strength': 'safe: Nothing is ever stronger than this on this shocker, whoever sends it.',
    'Max length': 'One press never lasts longer than this.',
    'Cooldown': 'How long viewers have to wait between two presses.',
  },
  chaster: {
    'Chaster': 'Shows your Chaster locks on panels with the Locks switch on, and lets viewers add time within the limits below.\nsafe: Viewers can never open your lock.',
    'Shown as': 'The name viewers see for your locks. The lock\'s own title is never shown.',
    'Show time left': 'Viewers see how long you are still locked. If Chaster hides the timer from you, it stays hidden for them too.',
    'Most per press': 'The most minutes one viewer can add at once. With 0 they can look but not add.\nwarn: Added time may be impossible to undo.',
    'Most per 24 hours': 'The most that all viewers together can add within 24 hours. A restart doesn\'t reset it.\nwarn: Added time may be impossible to undo.',
    'Cooldown': 'How long viewers have to wait between two changes.',
    'Take time off': 'Viewers can also make your time shorter, if the permissions of your lock on Chaster allow it.',
    'Active now': 'The locks that are running on your account now.',
  },
  emlalock: {
    'Emlalock': 'Shows your Emlalock session on panels with the Locks switch on, and lets viewers add time within the limits below.\nsafe: Viewers can never open your lock.',
    'User id': 'The user id from your Emlalock settings, under API.',
    'Shown as': 'The name viewers see for your lock.',
    'Show time left': 'Viewers see how long you are still locked. If Emlalock hides the timer from you, it stays hidden for them too.',
    'Most per press': 'The most minutes one viewer can add at once. With 0 they can look but not add.\nwarn: Added time may be impossible to undo.',
    'Most per 24 hours': 'The most that all viewers together can add within 24 hours. A restart doesn\'t reset it.\nwarn: Added time may be impossible to undo.',
    'Cooldown': 'How long viewers have to wait between two changes.',
    'Active now': 'The session that is running on your account now.',
  },
  intiface: {
    'Intiface': 'Connects your Bluetooth toys through the free Intiface Central app. Viewers can use them on panels with the Toys switch on.\nneeds: Needs Intiface Central, running on this PC.',
    'Address': 'Where Intiface Central listens. Change it only if you changed it there.',
    'Max level': 'What a viewer sets as full is this much of the real full.\nsafe: No toy here ever goes above this.',
    'Toys': 'The toys that are connected now.',
  },
  lovense: {
    'Lovense': 'Uses the toys in your Lovense Remote app, on a phone or PC in the same network. Viewers can use them on panels with the Toys switch on.\nneeds: Needs Game Mode, turned on in Lovense Remote.',
    'Address': 'The address that Lovense Remote shows under Game Mode. It is different for each phone or PC.',
    'Max level': 'What a viewer sets as full is this much of the real full.\nsafe: No toy here ever goes above this.',
    'Toys': 'The toys that are connected now.',
  },
  coyote: {
    'DG-LAB Coyote': 'Connects your Coyote box over Bluetooth, without the DG-LAB app. Viewers can use it on panels with the E-stim switch on.',
    'Name A': 'What viewers see for channel A, such as where you wear it.',
    'Max A': 'The most that channel A can give. 0 hides it from viewers.\nsafe: Channel A never goes above this, from viewers or Kinks.',
    'Name B': 'What viewers see for channel B, such as where you wear it.',
    'Max B': 'The most that channel B can give. 0 hides it from viewers.\nsafe: Channel B never goes above this, from viewers or Kinks.',
    'Status': 'If the box is connected, how strong each channel is now, and its battery.',
  },
  shock_button: {
    'VRC Shock Button': 'Puts the button of LiaWare\'s VRC Shock Button on your panels.\nwarn: Real shocks. How strong and how long is set in that app, not here.\nneeds: Needs the VRC Shock Button app, and its button on your avatar.',
    'Cooldown': 'How long viewers have to wait between two presses.',
    'Status': 'If the app runs and your avatar has the button.',
  },
  sps: {
    'SPS stats': 'Counts what happens with the SPS holes and plugs on your avatar: sessions, thrusts, how deep, how fast and your records. You find it all on the Stats page.',
    'Ends after': 'A session ends when nothing touched you for this long. The next touch starts a new one.',
    'Your numbers': 'Opens the Stats page, with everything counted so far.',
    'Right now': 'Viewers see how deep and how fast it is at this moment.',
    'This session': 'Viewers see thrusts, time and pace since this session began.',
    'Today and last 7 days': 'Viewers see your numbers of today and of the last week.',
    'All time': 'Viewers see everything you counted since you turned it on.',
    'Records': 'Viewers see your best ones, such as the longest session and the fastest pace.',
    'Solo and with others': 'Viewers see how much of it was by yourself and how much with someone.',
    'Zones': 'Viewers see the numbers for each hole and plug, by the names they have on your avatar.',
    'Thrust counter': 'One simple number that goes up with every thrust. It works without the rest of the SPS stats.',
    'Counted': 'How many thrusts so far.',
    'Parameter': 'The sensor that counts thrusts. Automatic uses your SPS holes and plugs.',
    'Count partners': 'Guesses how many people you had: each hole or plug in use counts as one. VRChat never tells who, so the same person counts again next time.',
    'Counts after': 'How long someone has to be in contact before they count as a partner. Higher leaves out people who only brush past.',
    'Rhythm check': 'When two holes move in the same rhythm it is most likely one person, so they count as one partner.',
    'Finishing': () => `Counts how often you finish and how much. It's a guess: ${pregPage.volume(nums().ml)} at 1.6 m, more when you are taller, and by your species and balls.`,
    'Less each time': 'Each time you finish there is less left for the next one. It fills up again while you rest.',
    'Refill takes': 'How long it takes from empty to full again. Heat makes it faster.',
    'Finishing > By voice': 'Saying that you finish counts as finishing once. What it listens for is set in Speech recognition.',
    'Cum effect': 'Starts the cum effect on your avatar when you finish, such as Thicc Water. Starting it from your menu counts as finishing too.',
    'Lasts': 'How long the effect stays on. Some packs have a set length, and then that one counts.',
    'Cum effect > By voice': 'Starts when you say that you finish. Only your own voice can do this.',
    'By movement': 'Starts when your movement looks like you finished: fast, then deep and still.\nwarn: It can guess wrong.',
    'From my menu': 'When you start the effect from your avatar\'s menu during a session, it counts as finishing once.',
    'Toggle': 'What starts the effect on your avatar. Automatic finds Thicc Water and many cock packs by their names.',
    'Get hard': 'You get hard within about 12 seconds when someone touches or uses you, or a viewer runs your toy. A minute after it stops you go soft again.',
    'Throb': 'Your cock throbs when you get close. How close is a guess from how long and how fast someone rides you, or comes from Z Arousal.',
    'Condom fills': 'While your avatar wears a condom, it fills up by how much you cum. A new one starts empty.',
    'Full after': 'How many normal loads fit in before it is full. A bigger load fills it faster.',
    'Balls empty': 'Your balls get smaller with every rope while you cum, and grow back while you rest.',
    'Empty size': 'How big your balls still are when they are empty. 0 is as small as the slider goes, higher leaves more.',
    'Erection': 'The slider or toggle that makes you hard. Automatic finds most cock packs by their names.',
    'Condom': 'The slider that fills the condom. Automatic finds it by its name.',
    'Species': 'What this avatar is changes how much you cum, and how your babies look. You pick it on the Body page.',
    'Chatbox': 'Shows your numbers over your head during a session. Switch and text are in Chatbox.',
  },
  pregnancy: {
    'Pregnancy': 'Your avatar can get pregnant: a belly that grows, kicks, labor and birth. Viewers see it on panels with the Womb card on.',
    'Status': 'How it is going now.',
    'Run by': 'What decides about your pregnancy now: Nyamote, the Pregnancy OSC app, or your avatar by itself.',
    'Pictures and numbers': 'Opens the Pregnancy page, with pictures of each stage, the journal and the nursery.',
    'Does everything work?': 'Checks what your avatar has, what is missing or off, and lets you try the belly for 8 seconds.',
    'Use Nyamote': 'Nyamote runs the pregnancy by itself and moves the belly. If the Pregnancy OSC app is open, that one takes over.',
    'Follow Pregnancy OSC': 'While the Pregnancy OSC app is open, Nyamote keeps its journal, and its kicks and births count here like your own.',
    'Jump to week': 'Moves the pregnancy to another week, forward or back.',
    'Species': 'What you are on this avatar decides how your next babies and eggs look. You pick it on the Body page.',
    'I can get others pregnant': () => `When you finish in someone, they can get pregnant from you, with a ${nums().sire}% chance each time. You see it under Carrying yours.`,
    'You finish': 'What to do when Nyamote notices that you finished in someone: count it by itself, or ask you first.',
    'By voice': 'Saying that you finish counts as a try, for you or for whoever you are in. What it listens for is set in Speech recognition.',
    'Length': 'How long a whole pregnancy takes in real time. It goes on while Nyamote and your PC are off.',
    'One per avatar': 'Each avatar has a pregnancy of its own, and only the one you wear shows it. Without this, all avatars share one.',
    'Extra size': 'The belly gets bigger than usual with more babies, and when you are past your date.',
    'Eggs': 'You lay eggs instead of giving birth. They lie in a nest and hatch later.',
    'Hatch after': 'How long the eggs lie there before the babies come out.',
    'Avatar groups': 'Put avatars that are the same character in one group, and they share one pregnancy.',
    'Another avatar': 'Adds one more avatar to this group.',
    'From SPS': 'Someone who finishes inside you counts as a try. Nyamote reads that from your avatar\'s SPS holes.',
    'Sockets': 'Which of your holes can get you pregnant. By itself it takes the ones named like a vagina.',
    'They finish': 'What to do when Nyamote notices that someone finished inside: count it by itself, or ask you first.',
    'Noticed by': 'How it ends looks for fast thrusts, then deep and still, then out. Deep for a while only looks at how deep and how long, once per session.',
    'How deep': 'How far in they have to be before it can count. 100% is all the way.',
    'How long': 'How many seconds they have to stay that deep before it counts.',
    'Chance': 'How likely you get pregnant each time someone finishes inside. From my cycle is high on your fertile days and low on the others.',
    'Fertile from': () => `From this hour of the day on your chance is ${nums().chances[3]}%. Outside your hours it is ${nums().chances[0]}%.`,
    'Until': 'At this hour your fertile time ends. It may go past midnight.',
    'Result after': 'How long you wait before you know if you are pregnant. Find out now on the Pregnancy page skips it.',
    'Save who was there': 'Remembers who was around when it happened, so that you can pick the other parent later.\nsafe: The names never leave this PC.',
    'Any socket': 'Every hole on your avatar counts, not only the ones named like a vagina.',
    'Only this': 'Only your own parameter counts. Nyamote guesses nothing from the movement any more.',
    'My parameter': 'If your avatar has a toggle that goes on when someone finishes inside, pick it here. It counts at once, whatever else is set.',
    'Belly pats': 'Viewers can pat your belly on the Womb card, and the baby kicks back on the picture.\nsafe: It moves no toy or shocker.',
    'Guesses': 'Viewers guess how many there are and on which day you give birth. At the birth your journal says who was right.',
    'Name votes': 'Viewers vote for one of up to 6 names that you wrote. They can\'t add their own.',
    'Labor > Starts': 'When labor begins: a surprise near the end, exactly on the due date, or only when you press the button.',
    'Labor > Takes': 'How many minutes it takes from the first contraction to the birth.',
    'Hide in public': 'In public instances your belly is hidden and labor waits. Nyamote reads from VRChat\'s log on this PC what kind of instance you are in.',
    'Keep switches': 'When you hide the belly or the sounds on one avatar, the others get the same setting when you put them on.',
    'Show other parent': 'Shows the name of the other parent on your Womb card.\nseen: Everyone who can open the panel sees the name.\nsafe: A guess is never shown, only a name that you picked.',
    'Feel it > Toys': 'Your own toys buzz with kicks and contractions, up to this strength and never above their max. 0 is off.',
    'VR controllers': 'Your controllers buzz with kicks and contractions, up to this strength. 0 is off.',
    'OscGoesBrrr': 'Sends kicks and contractions to OscGoesBrrr on this PC, for the toys it runs. 0 is off.',
    'Shockers > Kicks': 'The shockers you pick below go off with kicks. A light kick is weaker than a hard one.\nwarn: They can go off at any moment. Safety mode stops them.',
    'Contractions': 'The shockers you pick below go off with every contraction during labor.\nwarn: They can go off at any moment. Safety mode stops them.',
    'Birth': 'The shockers you pick below go off once, when the baby is born.\nwarn: They can go off at any moment. Safety mode stops them.',
    'From Pregnancy OSC too': 'Also when the Pregnancy OSC app runs the pregnancy.\nwarn: That app can use shockers by itself, so leave this off if it does.',
    'What it does': 'If the shocker vibrates, beeps or shocks.',
    'Kick strength': 'How strong the hardest kick is. Lighter kicks are weaker.',
    'Shockers > Length': 'How long it goes off each time.',
    'Max strength': 'safe: Kicks and labor never get stronger than this on this shocker.',
    'Max length': 'Kicks and labor never last longer than this on this shocker.',
    'Chatbox': 'Writes kicks, labor, the birth and your week over your head. Switches and text are in Chatbox.',
  },
  arousal: {
    'Z Arousal': 'Works with the Z Arousal Framework, which keeps how turned on your avatar is. Nyamote reads that level, and Throb and your robot lights follow it.',
    'Now': 'How aroused your avatar is now. At 100% you climax.',
    'Arousal': 'The level on your avatar. Automatic finds the framework by its name.',
    'Count climaxes': 'When the level reaches the top, it counts as finishing in your SPS stats, once a minute at most.',
    'Climax too': 'When Nyamote notices or hears that you finish, your avatar climaxes too.',
    'Calm down': 'A few seconds after you finish, the level goes back to zero.',
    'From SPS': 'The level climbs while someone is in any of your holes or on your plug, not only at the framework\'s own sensors.',
    'From toys': 'The level climbs while viewers run your toy. That alone stops at 90%, so a toy never makes you climax.\nsafe: The framework\'s own lock always wins.',
  },
  musk: {
    'Musk': 'Clouds of musk come from your avatar after you cum, and from anything else you turn on below. It works with The Musk System, musk in cock packs and ours.',
    'Now': 'How strong your musk is now.',
    'Fades after': 'How long the musk of one usual load stays. A bigger load lasts longer, a small one shorter.',
    'Most': 'Your musk never gets stronger than this. It works only for musk with a strength slider, a toggle is on or off.',
    'Breath': 'Musk at your mouth. Automatic finds it by its name.',
    'Arms': 'Musk under your arms. Automatic finds it by its name.',
    'Body': 'Musk around your whole body. Automatic finds it by its name.',
    'Groin': 'Musk at your groin. Automatic finds it by its name.',
    'Rear': 'Musk at your butt. Automatic finds it by its name.',
    'Feet': 'Musk at your feet. Automatic finds it by its name.',
    'Musk from > Finishing': 'When you cum, musk rises from your groin.',
    'Finished inside': 'When someone cums in you, musk rises from that spot.',
    'Full balls': 'The longer you don\'t finish, the more musk there is at your groin. It starts once you are full again.',
    'Musk from > Arousal': 'The closer you get, the more musk there is at your groin.',
    'Musk from > Heat': 'While you are in heat or rut, musk comes from your groin, arms and breath.',
    'Musk from > Sweat': 'Musk comes from your arms, body and feet when you have a reason to sweat.',
    'Musk from > Feet': 'Musk comes from your feet while someone is at them, in VRChat or on a panel.',
  },
  vore: {
    'Vore': 'You can eat people in VRChat. The part of your body they go into grows, and goes back when they are out.\nsafe: It never changes their avatar.',
    'Who is inside, and your numbers': 'Opens the Vore page. There you add someone, let them out and see your totals.',
    'Oral vore': 'They go in through your mouth and your belly grows.',
    'Cock vore': () => `They go in through your cock and your balls grow. If you digest them, you cum ${nums().boost}x as much a few times.`,
    'Breast vore': 'They go into your breasts, and those grow.',
    'Anal vore': 'They go in from behind and your belly grows.',
    'On this avatar': 'The vore system Nyamote found on the avatar you wear. With a known one you don\'t have to pick anything.',
    'Size slider': 'The slider that makes this part bigger. It is the one picked under Sizes on the Body page.',
    'Biggest': 'How far the size slider may go when you are full. Lower it if your avatar looks broken at 100%.',
    'SPS eats': 'Whoever has your plug all the way in for 3 seconds gets eaten by your cock.',
    'Eats by itself': 'A sensor or toggle on your avatar. When it goes on, someone goes in, without you adding them here.',
    'Auto let out': 'When that sensor or toggle goes off, everyone in this part is let out.',
    'Tell another system': 'Sets this on your avatar while someone is inside, so another system knows. A toggle goes on, a number shows how many, a slider how full.',
    'Swallowing takes': 'How long someone goes down before they are all the way in. The part grows during that time.',
    'Biggest at': 'With this many people inside, the part is as big as it gets. Fewer people make it smaller.',
    'They struggle': 'Whoever is inside moves now and then, and that part of you wobbles.',
    'Digestion': 'Whoever is inside is slowly digested, and the part shrinks until they are gone. Without this they stay until you let them out.',
    'Starts after': 'How long someone is safe inside you before digestion begins. 0 starts right away.',
    'Takes': 'How long it takes until nothing is left of them.',
    'Struggles': 'Viewers get a button that makes whoever is inside struggle.',
    'Requests': 'Viewers can ask you to eat them.\nsafe: Nothing happens until you say yes.',
    'Open seat': 'When you say yes to a viewer, a free seat in your vore system opens for them. It closes after 5 minutes if nobody gets in.',
    'Get eaten': 'Nyamote notices when you are the one inside someone, and shows how far digestion is. You can also say it yourself on the Vore page.',
    'Show on panels': 'Viewers see that you got eaten and how far you are digested.\nsafe: They never see by whom.',
    'Move PreyThing': 'Turns on the digestion stages of PreyThing on your avatar, as far as the one who ate you tells.\nneeds: Needs PreyThing\'s own digestion switch, turned on.',
    'Sensor': 'What on your avatar feels that you got eaten. Automatic finds PreyThing and ours.',
    'Chatbox': 'Writes over your head how many are inside you, or that you got eaten. Switch and text are in Chatbox.',
  },
  kink: {
    'Kinks': 'A box of kinks, each with its own switch. Turn on only what you like. Viewers can use some of them.\nneeds: Needs the Kinks switch on your panel, for viewers.',
    'Last': 'The last thing that happened here.',
    'Who can': 'Which viewers can do this to you: everyone on your panel, only the friend who holds your collar, or nobody.',
    'Show on panels': 'Viewers see it on your Kinks card, too.',
    'Vest': 'You feel it on your haptic vest.\nsafe: Never above its max strength.',
    'Toys': 'Your toys buzz each time. After 30 seconds they rest for 10.\nwarn: Anyone near you can set that off.',
    'Coyote': 'Your Coyote gives a pulse each time. After 30 seconds it rests for 10.\nwarn: Anyone near you can set that off.',
    'Shocker': 'Your shocker goes off.\nwarn: Anyone near you can set it off, once in 10 seconds and 20 times an hour at most.',
    'Which': 'The shocker that is used. Only those set up in OpenShock or PiShock are in the list.',
    'It does': 'If the shocker vibrates, beeps or shocks.',
    'Strength': 'How strong it is, as a part of the max you set for that device.',
    'Length': 'How long the shocker goes off. Its own max length still counts.',
    'Sets': 'What goes on on your avatar while you are locked in this one.',
    'To': 'What it changes to. Your own value comes back after.',
    'Biggest': 'You don\'t get bigger than this, however much there is.',
    'Drips': 'The toggle that makes your avatar drip. Automatic finds Thicc Water and some milk systems by their names.',
    'So far': 'How often it happened until now.',
    'Now': 'How it is at this moment.',
    'Collar': 'One friend holds your collar. They can reward and punish you, and use what is set to Who holds my collar.\nsafe: You can take it back any time.',
    'Reward': 'What happens when the holder of your collar presses Reward. Try it runs it now, without the lock time.',
    'Punishment': 'What happens when the holder of your collar presses Punish. Try it runs it now, without the lock time.',
    'Collar > Toys': 'How strong every connected toy buzzes, as a part of its own max. 0 leaves the toys out.',
    'Collar > Pattern': 'How the toys buzz: steady, or one of your own saved patterns.',
    'Collar > For': 'How many seconds it goes on.',
    'Collar > Shocker': 'Which shocker goes off. None leaves shockers out.',
    'Collar > Coyote': 'How strong your Coyote is, as a part of the max of each channel. 0 leaves it out.',
    'Collar > Lock time': 'Minutes added to your Chaster or Emlalock lock. Below 0 takes time off. The limits of that lock still count. 0 leaves it out.\nwarn: Added time may be impossible to undo.',
    'Ask first': 'You ask if you may finish, by voice or with a button. They answer on your panel with Yes, Not yet or Denied.',
    'Punish me without a yes': 'If you finish without a yes, the punishment from Collar starts, once a minute at most.\nwarn: It counts even if you never asked.',
    'Who answers': 'Who gets your question: every viewer, or only the friend who holds your collar.',
    'You say': 'The phrase that asks for you.\nmic: Only your own microphone counts.',
    'Not yet': 'With the answer Not yet, every toy falls to this part of its strength.',
    'Ask first > For': 'How long Not yet holds your toys down, until it ends or they give another answer.',
    'Denied': 'With the answer Denied, every toy stops and stays off for this long.',
    'Pulse edging': 'Your pulse holds you at the edge: when it gets too fast your toys ease off, and they build up again once you calm down.',
    'Too fast': 'From this pulse on the toys ease off. They come back once you are 10 beats below it.',
    'Down to': 'How much of their strength the toys keep while your heart races. 0 stops them.',
    'Toys now': 'How much of their strength your toys get at this moment.',
    'Aftercare': 'Quiet time after play. Your toys fade out over 20 seconds.\nsafe: No toy, shocker, vest or viewer can start anything until it ends.',
    'Aftercare > Lasts': 'How long the quiet time is. You can end it earlier.',
    'After I finish': 'The quiet time begins by itself after you finish.',
    'Bondage': 'Viewers can lock cuffs, a gag, a blindfold or a pose on your avatar for some time.\nsafe: You can always free yourself.',
    'Bondage > Name': 'What viewers see for this one.',
    'At most': 'The longest time it can stay locked on. Viewers can\'t go past it.',
    'And': 'What else this one sets on your avatar. It all goes on and off together.',
    'Not in the list?': 'Nyamote watches your avatar\'s menu for a minute. Put the bondage on there, and it remembers what changed and adds it here.',
    'Put it on in your avatar\'s menu now': 'Nyamote is watching. What you change now becomes one item in the list.',
    'My real lock too': 'When a viewer locks you in game, your Chaster or Emlalock lock gets the same time on top, within its own limits.\nwarn: Getting free in game doesn\'t open your real lock.',
    'Pet play': 'Viewers give you commands like Sit or Speak, and treats when you are good.',
    'Pet name': 'What viewers see and call you on the Kinks card.',
    'Headpat treats': 'Each headpat that your avatar feels counts as a treat.',
    'Command': 'The word on the button that viewers press.',
    'Pet play > Sets': 'What the command does on your avatar, such as a pose. With nothing here you read the command and do it yourself.',
    'Pet play > For': 'How long your avatar keeps it. 0 is until the next command.',
    'Hypnosis': 'You sink into a trance that gets deeper over time, with the hypno effect your avatar has. A button, a word, heat or a viewer can start it.\nsafe: You can wake up any time.',
    'Deepest after': 'How many minutes until you are all the way under.',
    'Wake up after': 'You wake up by yourself after this time. You can always wake up earlier with Wake or your word.',
    'In heat': 'Going into heat or rut also puts you in a trance.',
    'Effect': 'What shows the trance on your avatar. Automatic finds hypno effects by their names.',
    'Trigger words': 'You say a phrase and one thing happens, such as your safeword, a toggle on your avatar or a buzz of your toys.\nsafe: The sound is never saved or sent.',
    'Trigger words > Status': 'If Nyamote is listening for your words now, and if not, why.',
    'Last heard': 'The last word of yours it understood.',
    'Trigger words > You say': 'The phrase to listen for. Two or three clear words work best.\nmic: Only your own microphone counts.',
    'What happens': 'What this phrase does. The safeword turns on Safety mode, frees you and stops your toys.',
    'Trigger words > Sets': 'What the word changes on your avatar.',
    'Trigger words > For': 'How many seconds it lasts. For a change on your avatar, 0 is until you say it again.',
    'Trigger words > Strength': 'How strong your toys buzz, as a part of their own max. It works only while you share.',
    'Not understood?': 'Opens a short lesson: you say the phrase three times and Nyamote learns how it sounds from you.',
    'Inflation': 'Viewers pump you up and you swell, then you slowly go down again. It moves the sliders under Sizes on the Body page.',
    'Belly': 'Your belly can be pumped up.',
    'Breasts': 'Your breasts can be pumped up.',
    'Balls': 'Your balls can be pumped up.',
    'Each pump': 'How much bigger one press makes you.',
    'Deflates in': 'How long it takes from full back to your normal size.',
    'Being filled': 'When someone finishes inside you, you swell up too.',
    'Inflation > Toys': 'You slowly swell while a viewer runs your toy.',
    'Milk': 'Your breasts fill with milk over time, also while your PC is off, until someone milks you.',
    'Full after': 'How many hours it takes from empty to full.',
    'You hold': 'How much milk there is when you are full. Each milking takes a part of it.',
    'Breasts grow': 'Your breasts get bigger as they fill up, and smaller when you are milked.',
    'Pregnancy boost': 'You fill up twice as fast while you are pregnant.',
    'Milk > Leaking': 'Your avatar drips milk about once a minute while you are almost full.',
    'Milked by': 'A sensor on your avatar that counts as being milked. Automatic finds the milk systems it knows.',
    'Works with': 'The milk system Nyamote found on your avatar. It works together with this by itself.',
    'Milk > Now': 'How full you are, and how much milk that is.',
    'Heat and rut': 'For some days you are in heat: you finish more, recover faster and get turned on by yourself. Viewers can see it if you want.',
    'Type': 'Only the word that is used. Both do the same.',
    'It starts': 'When you start it yourself, every so many days, or in the fertile days of your cycle.',
    'Heat and rut > Lasts': 'How many days it goes on. You can end it earlier.',
    'Every': 'How many days there are from one start to the next.',
    'Finish bigger': () => `You cum more each time while you are in heat, and fill up again ${nums().heat_rest}x as fast.`,
    'Arousal climbs': 'Your Z Arousal level climbs to half without anyone touching you.',
    'Heat and rut > Leaking': 'Your avatar drips about once a minute while you are in heat.',
    'Use counter': 'Counts how often you got used, and shows it with tally marks or writing on your avatar if it has them.',
    'Counts when': 'Counts only when someone finishes inside you, or already when someone was inside for 10 seconds.',
    'Daily wash': 'The marks are gone the next day. Your total stays.',
    'Marks': 'What shows the marks on your avatar: a number, a slider, or toggles with numbers in their names. Automatic finds them.',
    'Slider max': 'At this count the slider is all the way up.',
    'Cum drunk': 'Every load inside goes to your head: first you blush, then you drool, then you get heart eyes. It wears off by itself.',
    'Sober after': 'How long it takes from completely gone back to sober.',
    'Blush': 'What makes your avatar blush. Automatic finds it by its name.',
    'Drool': 'What makes your avatar drool. Automatic finds it by its name.',
    'Heart eyes': 'What gives your avatar heart eyes. Automatic finds it by its name.',
    'Scent marking': 'Whoever finishes in you leaves their scent on you, and it shows with the musk on your avatar. After three times you are claimed.',
    'Stays': 'How many hours the scent stays on you.',
    'Long hugs': 'Someone who hugs you for 10 seconds leaves their scent too, once in 5 minutes.',
    'Their name': 'Viewers read whose scent it is. Only a linked partner who finished in you has a name here.\nwarn: Ask your partner first.',
    'Exhibitionism': 'While your clothes are off, your Z Arousal level climbs by who can see you.',
    'Exposed when': 'A toggle for clothes on your avatar. While it is like this, you count as exposed.',
    'Is': 'If you are exposed while the toggle is on, or while it is off.',
    'Exhibitionism > Viewers': 'Every viewer on your panels turns you on a bit more.',
    'Someone close': 'Someone at your touch sensors turns you on, much more than a viewer does.',
    'Exhibitionism > At most': 'Being seen never takes your arousal higher than this.',
    'Tentacles and slime': 'Tentacles or slime creep up your body in five steps, and sink back when it stops.\nsafe: Free me ends it at once.',
    'Someone inside': 'They climb while someone is in one of your holes.',
    'Under a foot': 'They climb while someone stands on you.',
    'All over after': 'How many seconds until you are completely covered.',
    'Slime': 'What shows it on your avatar. Automatic finds it by its name.',
    'Watersports': 'Your bladder fills up over hours, also while your PC is off. Viewers can tell you to hold it or let go.',
    'Watersports > Full after': 'How many hours it takes until you really have to go. Drink fills it faster.',
    'Accidents': 'If you stay completely full for a minute, you can\'t hold it any more.',
    'Stream': 'What shows the stream on your avatar. Automatic finds it by its name.',
    'Spanking': 'A fast hand on your butt counts as a spank and leaves it red for a while.\nneeds: Needs a sensor on your avatar, from our Unity package for example.',
    'Arousal': 'Each spank turns you on a bit more, up to 80%.',
    'Red for': 'How many minutes the red needs to fade.',
    'Hand': 'The sensor on your butt. Automatic finds ours and a few others by their names.',
    'Red skin': 'What shows the red on your avatar: red skin or handprints. Automatic finds it by its name.',
    'Marks > Show on panels': 'Viewers see how many marks you have.',
    'Lipstick': 'A mouth on your neck, chest or thighs leaves lipstick after one second. Under Advanced you pick what shows it.',
    'Hickeys': 'A mouth that stays for 3 seconds leaves a hickey. Under Advanced you pick what shows it.',
    'Bites': 'A mouth that stays for 6 seconds leaves a bite. Under Advanced you pick what shows it.',
    'Gone after': 'How many hours the marks stay. Wash off takes them away at once.',
    'Wax': 'Hot wax from someone\'s candle sticks to your chest, belly or back.\nneeds: Needs our Unity package, for both of you.',
    'Falls off after': 'How many minutes the wax stays. Peel off takes it away at once.',
    'Feel it for real > Toys': 'Your toys answer to what happens here: two short buzzes for a treat, a long one for a command, a rising one for a pump. Air and suction toys squeeze.',
    'Pulse boost': 'The faster your heart beats, the faster your milk comes in and your arousal climbs.',
    'Resting pulse': 'Your pulse when you are calm. The boost starts here and is full at 60 beats above it.',
    'Growing': 'What you do makes your avatar grow by some steps of Height. With Shrink back in Height you get small again later.',
    'Growing > You finish': 'How many steps you grow when you finish, once a minute at most.',
    'Eating': 'How many steps you grow when someone goes into you, and again when they are digested.',
    'Headpats': 'How many steps you grow for every ten headpats.',
    'Fast pulse': 'How many steps you grow when your pulse goes over the line you set, once a minute at most.',
    'From': 'The pulse that makes you grow.',
    'Being worshipped': 'How many steps you grow for each minute that someone is at your feet.',
    'Stomping': 'How many steps you grow when you stand on someone.',
    'Growing > Toys': 'Your toys buzz with every pulse of a growth spurt.',
    'Footsteps': 'You feel when someone walks near you, heavier the closer and the bigger they are.\nneeds: Needs Feet from our Unity package, on your avatar.',
    'Only bigger people': 'Only steps of people about one and a half times as tall as you count. Without this everyone near you counts.',
    'Stomps': 'A foot that stays on you for half a second is a stomp. After 3 seconds you are trapped under it until it lifts.',
    'Footsteps > Show on panels': 'Viewers see when you are under a foot.\nsafe: They never see whose.',
    'Footsteps > Shocker': 'Your shocker goes off when someone steps near you or on you.\nwarn: Anyone near you can set it off, once in 10 seconds and 20 times an hour at most.',
    'Foot play': 'Counts hands, a mouth and a cock at your feet, and your feet on others.\nneeds: Needs Feet from our Unity package, or an SPS spot at your feet.',
    'Foot play > Arousal': 'Your Z Arousal level climbs while someone plays with your feet, up to 90%.',
    'Foot play > Toys': 'Your toys buzz while someone plays with your feet.\nwarn: Anyone near you can set that off.',
    'Tickling': 'Quick touches at your soles fill a meter in about 8 seconds. When it is full you laugh, and then you have 30 seconds of rest.',
    'Foot play > Sets': 'What goes on on your avatar, such as a laughing face. Under Laugh when you are tickled, under Reaction while a viewer touches your soles.',
    'Foot play > For': 'How many seconds your avatar keeps laughing.',
    'On panels': 'Viewers get a picture of your soles on the Kinks card. They rub, tickle or kiss it with a finger or the mouse.',
    'Foot play > Who can': 'Which viewers can touch the picture: only the friend who holds your collar, or everyone on your panel.',
    'Panel toys': 'Your toys buzz while a viewer touches your soles on the picture.\nsafe: They stop when they let go.',
    'Panel Coyote': 'Your Coyote runs while a viewer touches your soles on the picture.\nsafe: It stops when they let go.',
    'Foot worship': 'The friend who holds your collar sends you to someone\'s feet for some minutes. The share of the time you really spent there counts.\nneeds: Needs Collar turned on, and Feet from our Unity package.',
    'Foot worship > At most': 'The longest time they can send you for.',
    'By itself': 'At the end your reward starts if you spent at least half of the time there, or else your punishment. Without this your holder decides.',
    'All numbers': 'Sets every count on this page back to zero. Your options stay.',
  },

  // The other tabs, by their name in index.html.
  home: {
    'Parameters': 'How many controls Nyamote found on the avatar you wear.',
    'Panel lock': 'You turned the lock on in your avatar\'s menu. Viewers can look, but change nothing.',
    'Sleep': 'If you are asleep or awake, as OyasumiVR says.',
    'Blocked parameters': 'Controls that are never sent to the server, such as systems of other apps. Click the number to see them and ask for a review.',
    'Safety mode': 'Stops everything that viewers started, and nobody can start anything new until you turn it off.\nsafe: Use it any time something is too much.',
  },
  settings: {
    'Account': 'The Nyamote account this PC is linked to.',
    'Device': 'The name of this PC on your account.',
    'Server': 'The Nyamote server this app talks to.',
    'OSC in': 'The port on this PC where VRChat\'s messages arrive.',
    'OSCQuery': 'The port where VRChat asks what Nyamote wants to hear.',
    'Service': 'The name under which VRChat finds Nyamote on this PC.',
    'Sync to the website': 'Keeps a copy of your stats, pregnancy and kinks on your Nyamote account, so that another PC can go on with them. Whichever copy is newest wins.\nseen: Your account keeps the copy on our server.',
    'Hide names': 'Hides the names of people and your notes in this window, for when others can see your screen.',
    'Start with Windows': 'Nyamote opens by itself when you sign in to this PC.',
    'Start with SteamVR': 'Nyamote opens by itself when you start SteamVR.',
    'Start in tray': 'Nyamote starts without a window. Click its icon next to the clock to open it.',
    'Keep in tray': 'When you close the window Nyamote goes on in the tray.\nwarn: Without this, closing the window stops sharing.',
    'Menu icons': 'Which set of pictures the menu on the left uses.',
  },
  preg: {
    'Anime Style': 'Draws the womb in the anime style, like on your panels. Without it you see a womb cut open from the front. It changes only this window.',
    'Womb Color': 'The color of the womb in this window. Babies, eggs and your panels keep their colors.',
  },
  body: {
    'Figure': 'The shape that is drawn here, for this avatar. Male and Both say that you have a cock, and only then finishing is counted for it.',
    'Hyper sizes': 'The figure grows much further when your sliders go up. It changes only this picture, not your avatar.',
    'Model': 'Shows your own avatar here instead of the figure. It was sent from Unity.\nsafe: It stays on this PC.',
    'Lively': 'Your avatar breathes, blinks and reacts when you touch it with the mouse.',
    'Species': 'What you are on this avatar. It sets how much you cum, and how your babies and eggs look.',
    'Eggs too': 'You also leave eggs each time you finish in someone. Insectoids do that by themselves.',
    'Balls size': 'Bigger balls mean more cum, by the balls slider of your avatar. Without this your balls don\'t count.',
    'Sizes > Breasts': 'The slider that makes your breasts bigger. Automatic finds it by its name.',
    'Sizes > Belly': 'The slider that makes your belly bigger. Automatic finds it by its name.',
    'Sizes > Butt': 'The slider that makes your butt bigger. Automatic finds it by its name.',
    'Sizes > Thighs': 'The slider that makes your thighs bigger. Automatic finds it by its name.',
    'Sizes > Cock': 'The slider that makes your cock bigger. Automatic finds it by its name.',
    'Sizes > Balls': 'The slider that makes your balls bigger. Automatic finds it by its name.',
    'Your numbers': 'Opens the Stats page, with everything counted so far.',
  },
  stream: {
    'Devices ran': 'How often your stream moved a device, out of the most you allow per stream.',
    'Edge': 'Tips and subs fill a bar, and your toys follow it. At 100% every toy stops for a while.',
    'Your stream may use': 'What actions can reach: only your avatar, also toys, vest and e-stim, or also shockers.\nsafe: Your stream can never touch your locks.',
    'Most per stream': 'After this many times no device runs any more until you start the next stream.',
    'SFW starter': 'Adds actions for any stream: a surprise look for a follow, a vote and a wheel. You can change or remove each one.',
    'Toy show': 'Adds tip levels for your toys, edging for subs and a command that denies you. You can change or remove each one.',
    'Giant stream': 'Adds actions that make you bigger for tips, follows and subs, and a command that makes you smaller. You can change or remove each one.',
    'Pet play': 'Adds a headpat on your vest for a follow, a treat on your toys for a tip, and commands for the ears or tail of the avatar you wear. You can change or remove each one.',
    'Name': 'What this action is called here and on the menu widget.',
    'Starts with': 'What sets it off: a tip, tokens, bits, a sub, a follow, a raid, channel points or a chat command. Only by hand is for goals, the wheel and Try it.',
    'From': 'The smallest amount that starts it. When several actions fit, the one with the highest amount runs.',
    'Command': 'The word people type in chat.',
    'Reward': 'The title of your channel point reward, exactly as it is on Twitch.',
    'Platform': 'Where it has to come from. Any counts all your platforms.',
    'Does': 'What happens when it starts.',
    'Preset': 'The look you get.',
    'Control': 'What changes on your avatar. Viewers can\'t change it until the time is over, then you get your own value back.',
    'Set to': 'What it changes to.',
    'Lasts': 'How long it goes on. With Deny, every toy stays off for that time, also for viewers.',
    'Pattern': 'How the toys move.',
    'Strength': 'How strong it is.\nsafe: Your own max for each device still counts.',
    'How much': 'How much you sweat.',
    'Each adds': 'How much one event fills the bar. It falls again by itself, and a bigger tip adds more.',
    'Strength at the top': 'How strong your toys are just below 100%.',
    'Denied for': 'How long every toy stays off when the bar reaches the end.',
    'They pull with': 'What people use to pull the bar to their side.',
    'Each': 'How much it takes to move the bar one step.',
    'Moves it': 'How far one step moves the bar.',
    'Strongest': 'How strong the toys are when the bar is all the way to one side.',
    'At most': 'The clock stops here by itself if you didn\'t finish.',
    'Counts': 'What the highest one is measured in.',
    'They stay': 'How long the winner can use your panel.',
    'What': 'Which part of you does something. It uses your own settings for that part.',
    'Way': 'If you grow or shrink.',
    'Steps': 'How many steps of Height you change. Your Smallest and Biggest still count.',
    'For each': 'You change by this many steps for each such amount, so a bigger tip does more. With 0 every amount does the same.',
    'Channel': 'Which channel of your Coyote runs.',
    'Shocker': 'Which shocker goes off.\nwarn: People on your stream set it off. Your own limits still hold.',
    'It does': 'If the shocker vibrates, beeps or shocks.',
    'Length': 'How long the shocker goes off.',
    'Combo': 'If the same comes again while it runs or waits, it lasts longer. Toys and the vest also get a little stronger.',
    'Rest after': 'How long this action can\'t start again after it ran.',
    'Sound': 'The sound the alert plays for this action. Usual is the one you picked for every alert.',
    'NSFW': 'Marks this as NSFW. Then only platforms you set to NSFW can start it, and SFW widgets leave it out.',
    'Your stream there is': 'An SFW platform never starts an NSFW action, such as toys or shockers.\nwarn: Set it to NSFW only where that is allowed.',
    'YouTube': 'If your stream there is SFW or NSFW. An SFW platform never starts an NSFW action, such as toys or shockers.',
    'Kick': 'If your stream there is SFW or NSFW. An SFW platform never starts an NSFW action, such as toys or shockers.',
    'Tip pages': 'If tips from pages like Streamlabs or Ko-fi are SFW or NSFW. From an SFW one, no NSFW action ever starts.',
    'Streamer.bot': 'A free program that brings in YouTube, Kick, Streamlabs, StreamElements, Ko-fi and more.\nneeds: Needs Streamer.bot, running on this PC.',
    'Port': 'The port of Streamer.bot\'s WebSocket server. 8080 unless you changed it there.',
    'Password': 'Only if you set one for the WebSocket server in Streamer.bot.',
    'Other tools': 'Gives you a private address on this PC. Any program that opens it can send a tip, a follow or a command.\nwarn: Keep the address to yourself.',
    'Supporters let people in': 'Someone who waits at your panel sees a 4-digit code. A subscriber or tipper types !join and that code in chat, and they come in.',
    'They may stay': 'How long someone who was let in this way can stay. They also leave when the stream ends.',
    'Widget': 'What you want to show on your stream. Each one is a Browser source of its own in OBS.',
    'Shows': 'SFW leaves every NSFW action out of this widget.',
    'Colour': 'The main color of this widget.',
    'Show names': 'The widgets name people.\nseen: Everyone on your stream sees who tipped or followed.\nsafe: Names of people on your panels are never shown.',
    'Currency': 'The three letters of your money, such as USD or EUR. Tips in another one start only actions that take any tip.',
    'For every alert': 'The sound each alert plays, unless an action has its own.',
    'Volume': 'How loud the alert widget plays your sounds.',
    'Goals': 'A bar that fills up over the stream. When one goal is reached, the next one starts.',
    'Count': 'What fills the bar. All goals count the same thing.',
    'Reached at': 'The amount that reaches this goal, counted from the start of the stream.',
    'Starts': 'The action that runs when this goal is reached.',
  },
};

const help = (() => {
  const WAIT = 500;

  /** What a line is about, as our own drawing. */
  const MARKS = {
    warn: '<path d="M12 3.6 2.8 19.6h18.4z"/><path d="M12 9.6v4.6M12 16.9v.1"/>',
    mic: '<rect x="8.8" y="2.8" width="6.4" height="11.4" rx="3.2"/><path d="M5.2 11.4a6.8 6.8 0 0 0 13.6 0M12 18.2v3M8.6 21.2h6.8"/>',
    seen: '<path d="M2 12c2.6-4.6 5.9-6.8 10-6.8S19.4 7.4 22 12c-2.6 4.6-5.9 6.8-10 6.8S4.6 16.6 2 12z"/><circle cx="12" cy="12" r="3"/>',
    needs: '<path d="M8.4 2.8v5M15.6 2.8v5M5.6 7.8h12.8v3.4a6.4 6.4 0 0 1-12.8 0zM12 17.6v3.8"/>',
    safe: '<path d="M12 2.8 4.4 5.6v6c0 4.8 3.2 8 7.6 9.8 4.4-1.8 7.6-5 7.6-9.8v-6z"/><path d="m8.6 11.9 2.5 2.5 4.4-4.8"/>',
  };

  /** A text as its lines: [what it is about or '', the words]. */
  const lines = (text) => text.split('\n').map((l) => { const m = /^(\w+): (.+)$/.exec(l); return m && MARKS[m[1]] ? [m[1], m[2]] : ['', l]; });

  /** For screen readers, where no picture is seen. */
  const spoken = (text) => lines(text).map(([mark, words]) => (mark === 'warn' ? `Warning: ${words}` : words)).join(' ');

  function drawn([mark, words]) {
    if (!mark) return el('p', {}, words);
    const pic = document.createElement('template');
    pic.innerHTML = `<svg viewBox="0 0 24 24">${MARKS[mark]}</svg>`;
    return el('p', { class: `mark ${mark}` }, pic.content.firstChild, el('span', {}, words));
  }

  /** The words on a row, without its short line and its value. */
  function nameOf(row) {
    const first = row.querySelector(':scope > span, :scope > label');
    const own = [...(first ?? row).childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent).join('').trim();
    return own.length > 1 && own.length < 60 ? own : '';
  }

  /** For a row whose name sits one deeper, in bold or beside a picture. */
  function titleOf(row) {
    const inner = row.querySelector(':scope > b, :scope > span > b, :scope > span > span:not(.hint), :scope > span > span > b');
    const deep = row.querySelector(':scope > span.pl b') ?? inner;
    return nameOf(row) || (deep?.textContent.trim() ?? '');
  }

  /** The text for a row: its card's own one first. */
  function find(page, card, row) {
    const texts = HELP[page] ?? {}, text = texts[`${card} > ${row}`] ?? texts[row];
    return (typeof text === 'function' ? text() : text) ?? '';
  }

  function pageOf(row) {
    return row.closest('#integ-detail') ? integSel : row.closest('.view')?.id.slice(4) ?? '';
  }

  function textOf(row) {
    const name = titleOf(row);
    if (!name) return '';
    const head = row.closest('.card')?.querySelector('.row, .card-h, .ch');
    return find(pageOf(row), head ? titleOf(head) : '', name);
  }

  /** The short line of an option with a text goes, except what is missing ("Needs SPS stats."): that stays in sight. */
  function dress(row) {
    const text = textOf(row);
    if (!text) return;
    row.classList.add('told');
    (row.querySelector('input, select, textarea, button') ?? row).setAttribute('aria-description', spoken(text));
    for (const line of row.querySelectorAll(':scope > span > .hint:not(.stay, .warn, [id])')) {
      const needs = /(?:^|\. )(Needs [^.]+\.)$/.exec(line.textContent)?.[1];
      if (needs) line.replaceChildren(needs);
      line.classList.toggle('stay', !!needs);
    }
  }

  let box, shown = null, timer = 0, quiet = '', at = null, typed = false;

  /** What is pointed at: a button with a text of its own, or else the option around it. */
  function seek(node) {
    const own = node?.closest?.('[title], [data-tip]'), row = node?.closest?.('.row.told');
    if (own && (!row || row.contains(own))) return { node: own, text: own.title || own.dataset.tip, own: true };
    return row ? { node: row, text: textOf(row) } : null;
  }

  function place(node) {
    const r = node.getBoundingClientRect(), b = box.getBoundingClientRect(), gap = 6, edge = 8;
    const below = r.bottom + gap + b.height <= innerHeight - edge || r.top < b.height + gap + edge;
    box.style.left = `${Math.max(edge, Math.min(r.left, innerWidth - b.width - edge))}px`;
    box.style.top = `${Math.max(edge, below ? Math.min(r.bottom + gap, innerHeight - b.height - edge) : r.top - gap - b.height)}px`;
  }

  /** The grey box of the system would come as well, so the title waits aside. */
  function aside(hit) {
    if (!hit.own || !hit.node.title) return;
    hit.node.dataset.tip = hit.node.title;
    hit.node.removeAttribute('title');
  }

  function back(hit) {
    if (!hit?.own || !hit.node.dataset.tip) return;
    if (!hit.node.title) hit.node.title = hit.node.dataset.tip;
    delete hit.node.dataset.tip;
  }

  function hide() {
    clearTimeout(timer);
    back(shown);
    shown = null;
    box.hidden = true;
  }

  function show(hit) {
    if (!hit.node.isConnected) return;
    box.replaceChildren(...(hit.own ? [el('p', {}, hit.text)] : lines(hit.text).map(drawn)));
    box.hidden = false;
    place(hit.node);
  }

  function aim(hit, wait) {
    if (hit && shown?.node === hit.node) return;
    hide();
    if (hit?.text !== quiet) quiet = '';
    if (!hit?.text || quiet) return;
    shown = hit;
    aside(hit);
    timer = setTimeout(show, wait, hit);
  }

  /** The page was drawn again: the same option under the mouse keeps its box. */
  function redrawn() {
    if (!shown || shown.node.isConnected) return;
    const open = !box.hidden, text = shown.text, hit = at && seek(document.elementFromPoint(...at));
    hide();
    if (hit?.text !== text) return;
    shown = hit;
    aside(hit);
    if (open) show(hit); else timer = setTimeout(show, WAIT, hit);
  }

  function start() {
    box = el('div', { id: 'help-box', hidden: '', 'aria-hidden': 'true' });
    document.body.append(box);
    for (const row of document.querySelectorAll('.row')) dress(row);
    new MutationObserver((list) => {
      const rows = new Set();
      for (const m of list) for (const n of m.addedNodes) if (n.nodeType === Node.ELEMENT_NODE && n !== box) {
        if (n.matches('.row')) rows.add(n);
        for (const r of n.querySelectorAll('.row')) rows.add(r);
      }
      rows.forEach(dress);
      redrawn();
    }).observe(document.body, { childList: true, subtree: true });
    const gone = () => { quiet = shown?.text ?? quiet; hide(); };
    document.addEventListener('pointerover', (e) => {
      if (e.pointerType === 'touch') return;
      at = [e.clientX, e.clientY];
      aim(seek(e.target), WAIT);
    });
    document.addEventListener('pointermove', (e) => { at = [e.clientX, e.clientY]; }, { passive: true });
    document.documentElement.addEventListener('pointerleave', () => { at = null; quiet = ''; hide(); });
    document.addEventListener('pointerdown', () => { typed = false; gone(); }, true);
    document.addEventListener('keydown', (e) => { typed = e.key === 'Tab'; gone(); }, true);
    document.addEventListener('focusin', (e) => { if (typed) { quiet = ''; aim(seek(e.target), WAIT); } });
    document.addEventListener('focusout', () => { if (typed) hide(); });
    document.addEventListener('scroll', () => hide(), true);
    addEventListener('blur', () => hide());
  }

  return { nameOf, find, textOf, lines, spoken, start };
})();
