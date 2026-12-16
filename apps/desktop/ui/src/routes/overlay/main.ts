import { mount } from 'svelte';
import '../../app.css';
import Overlay from './Overlay.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('#app element missing');

export default mount(Overlay, { target });
