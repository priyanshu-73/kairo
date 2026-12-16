import { mount } from 'svelte';
import '../../app.css';
import Badge from './Badge.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('#app element missing');

export default mount(Badge, { target });
