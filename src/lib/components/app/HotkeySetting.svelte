<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import { Label } from '$lib/components/ui/label';
  import {
    heldModifiers,
    hotkeyFrom,
    shouldCancelHotkeyRecording,
  } from '$lib/logic/hotkey';
  import { isWindows } from '$lib/platform';

  interface Props {
    id: string;
    label: string;
    /** As config.json has it; '' is off. */
    value: string;
    defaultValue: string;
    /** Shown under the buttons. */
    description: string;
    warning?: string;
  }

  let {
    id,
    label,
    value = $bindable(),
    defaultValue,
    description,
    warning = '',
  }: Props = $props();

  let recording = $state(false);
  let held = $state('');
  let buttonEl = $state<HTMLElement | null>(null);
  /** The key that ended the recording, while it is still held. */
  let lastKey = '';

  function cancel() {
    recording = false;
    held = '';
  }

  function start(e: MouseEvent) {
    // macOS WebKit does not focus a button on click, so onblur would never fire.
    (e.currentTarget as HTMLElement).focus();
    held = '';
    recording = true;
  }

  function onPointerdown(e: PointerEvent) {
    const insideButton =
      buttonEl !== null &&
      e.target instanceof Node &&
      buttonEl.contains(e.target);
    if (shouldCancelHotkeyRecording(recording, insideButton)) {
      cancel();
    }
  }

  function onKeydown(e: KeyboardEvent) {
    const heldOn = e.repeat && e.code === lastKey;
    if (!recording && !heldOn) return;
    // Keeps F5, Alt or Tab from doing their usual thing.
    e.preventDefault();
    e.stopPropagation();
    // Still down from starting the recording with Enter, or from ending it.
    if (e.repeat) return;
    lastKey = e.code;
    if (e.code === 'Escape') {
      cancel();
      return;
    }
    held = heldModifiers(e);
    const hotkey = hotkeyFrom(e, { macOS: !isWindows });
    if (hotkey !== null) {
      value = hotkey;
      cancel();
    }
  }

  function onKeyup(e: KeyboardEvent) {
    if (e.code === lastKey) lastKey = '';
    if (recording) held = heldModifiers(e);
  }
</script>

<svelte:window
  onkeydowncapture={onKeydown}
  onkeyupcapture={onKeyup}
  onpointerdowncapture={onPointerdown}
  onblur={cancel}
/>

<div class="space-y-2 pt-3">
  <Label for={id} class="text-sm font-medium">{label}</Label>
  <div class="flex gap-2">
    <Button
      bind:ref={buttonEl}
      {id}
      aria-label="{label}: {value || '사용 안 함'}"
      variant="outline"
      size="sm"
      class="flex-1 {recording ? 'border-primary' : ''}"
      onclick={start}
      onblur={cancel}
    >
      {#if recording}
        {held || '키를 누르세요 (Esc: 취소)'}
      {:else}
        {value || '사용 안 함'}
      {/if}
    </Button>
    <Button
      variant="ghost"
      size="sm"
      onclick={() => (value = defaultValue)}
      disabled={value === defaultValue}
    >
      기본값
    </Button>
    <Button
      variant="ghost"
      size="sm"
      onclick={() => (value = '')}
      disabled={value === ''}
    >
      사용 안 함
    </Button>
  </div>
  {#if warning}
    <p class="text-xs text-destructive">{warning}</p>
  {/if}
  <p class="text-xs text-muted-foreground">{description}</p>
</div>
