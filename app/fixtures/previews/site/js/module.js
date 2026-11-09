// An ES module importing a sibling: needs same-origin module loading.
import { greeting } from './util.js';
window.MODULE_RAN = true;
window.addEventListener('load', () => report('module', greeting === 'hello' ? 'ok' : 'bad'));
