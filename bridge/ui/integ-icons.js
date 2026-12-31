// The integrations' icons. app.js runs after this file. INTEG_LOGOS have their app's own logo in logos/<id>.png;
// INTEG_ICONS are our own drawings: 24×24, only strokes.
'use strict';

const INTEG_LOGOS = ['chaster', 'coyote', 'emlalock', 'intiface', 'leash', 'lovense', 'openshock', 'pishock', 'shock_button', 'sleep', 'sps', 'xsoverlay'];

const INTEG_ICONS = {
  streaming: '<rect x="3" y="5" width="18" height="12" rx="2.5"/><path d="M10 8.5v5l4.5-2.5zM8 20.5h8"/>',
  music: '<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>',
  heart_rate: '<path d="M12 20C6 16 3 12.5 3 9a4.5 4.5 0 0 1 9-1 4.5 4.5 0 0 1 9 1c0 3.5-3 7-9 11z"/><path d="M6 11.5h3l1.5-3 2.5 6 1.5-3H18"/>',
  height: '<circle cx="8" cy="5" r="2.2"/><path d="M8 7.5V14M5 10h6M8 14l-2.5 6M8 14l2.5 6M18 4v16M15.5 6.5 18 4l2.5 2.5M15.5 17.5 18 20l2.5-2.5"/>',
  speech: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3M8.5 21h7"/>',
  chatbox: '<path d="M5 4h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-6l-5 4v-4H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM7.5 8.5h9M7.5 11.5h5"/>',
  counters: '<path d="M7 12V6.5a1.5 1.5 0 0 1 3 0V11V4.5a1.5 1.5 0 0 1 3 0V11V5.5a1.5 1.5 0 0 1 3 0V12V8.5a1.5 1.5 0 0 1 3 0V14c0 4-2.5 7-6.5 7-3 0-4.5-1.5-6-4L4 13a1.5 1.5 0 0 1 2.5-1.5L8 13"/>',
  vest: '<path d="M8 3 5 5v16h14V5l-3-2c0 3-1.5 5-4 5S8 6 8 3z"/><path d="M12 8v13"/><path d="M8.5 12h.01M8.5 16h.01M15.5 12h.01M15.5 16h.01" stroke-width="2.6"/>',
  robot: '<rect x="5" y="8" width="14" height="11" rx="3"/><path d="M12 8V4M9.5 16h5"/><circle cx="12" cy="3.5" r="1"/><path d="M9 12.5h.01M15 12.5h.01" stroke-width="2.6"/>',
  sweat: '<path d="M9 3.5c3 4 4.5 6.5 4.5 9a4.5 4.5 0 0 1-9 0c0-2.5 1.5-5 4.5-9zM17.5 12c1.8 2.4 2.7 4 2.7 5.4a2.7 2.7 0 0 1-5.4 0c0-1.4.9-3 2.7-5.4z"/><path d="M7 13c0 1.2.8 2 2 2"/>',
  nearby: '<circle cx="6" cy="9" r="2.5"/><circle cx="18" cy="9" r="2.5"/><path d="M2.5 19c0-3 1.5-5 3.5-5s3.5 2 3.5 5M14.5 19c0-3 1.5-5 3.5-5s3.5 2 3.5 5M10.5 7.5c1-1 2-1 3 0M9.5 5c1.7-1.5 3.3-1.5 5 0"/>',
  pregnancy: '<path d="M9 3.5a2 2 0 1 0 .01 0M9 8c-2 2-2.5 4-2.5 6.5L8 21h5l.5-3c3-.5 4.5-2.5 4.5-5S15.5 8.5 12.5 8.5z"/><path d="M13.5 14.5c-1.2-.8-1.6-1.4-1.6-2a.8.8 0 0 1 1.6-.2.8.8 0 0 1 1.6.2c0 .6-.4 1.2-1.6 2z"/>',
  arousal: '<path d="M12 21c-4 0-7-2.7-7-6.5 0-3 2-4.5 3-7 1.5 1 2 2 2 3.5C11.5 9 13 6 12 3c4 2 7 6 7 11 0 4-3 7-7 7z"/>',
  musk: '<path d="M7 20c-2.5-2-2.5-4 0-6s2.5-4 0-6 0-3.5 1-5M12.5 21c-2.5-2-2.5-4 0-6s2.5-4 0-6 0-3.5 1-5M18 20c-2.5-2-2.5-4 0-6s2.5-4 0-6 0-3.5 1-5"/>',
  vore: '<path d="M3 11C3 6.5 7 3.5 12 3.5s9 3 9 7.5l-3 0-1.5 2.5L15 11H9l-1.5 2.5L6 11zM4 15.5c1 3 4 5 8 5s7-2 8-5"/>',
  kink: '<path d="M4 6c0 5 3.5 8 8 8s8-3 8-8"/><circle cx="12" cy="17.5" r="3.5"/><path d="M8 12.8v.01M16 12.8v.01" stroke-width="2.6"/>',
};
