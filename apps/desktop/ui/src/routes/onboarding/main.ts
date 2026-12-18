import { mount } from 'svelte';
import '../../app.css';
import Onboarding from './Onboarding.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('#app element missing');

export default mount(Onboarding, { target });
