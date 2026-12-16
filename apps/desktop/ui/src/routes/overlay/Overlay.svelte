<script lang="ts">
  /**
   * The see-through overlay. Clicks pass through it (set in Rust).
   *
   * It draws nothing by itself: there is deliberately no glowing frame
   * around the screen. The jelly badge shows when Kairo is working.
   * M3 draws annotations here (circles, arrows, labels) only when the model
   * asks to point something out.
   */
  import { onMount } from 'svelte';
  import { connectSession } from '../../stores/session.svelte';

  onMount(() => {
    void connectSession();
  });
</script>
