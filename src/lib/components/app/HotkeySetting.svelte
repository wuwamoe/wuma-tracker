<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import { Label } from '$lib/components/ui/label';
  import { DEFAULT_CHECK_NEAREST_KEY } from '$lib/logic/config-payload';
  import { heldModifiers, hotkeyFrom } from '$lib/logic/hotkey';
  import { config } from '$lib/state/config.svelte';

  let recording = $state(false);
  let held = $state('');
  /** The key that ended the recording, while it is still held. */
  let lastKey = '';

  function start() {
    held = '';
    recording = true;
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
      recording = false;
      return;
    }
    held = heldModifiers(e);
    const hotkey = hotkeyFrom(e);
    if (hotkey !== null) {
      config.checkNearestKey = hotkey;
      recording = false;
    }
  }

  function onKeyup(e: KeyboardEvent) {
    if (e.code === lastKey) lastKey = '';
    if (recording) held = heldModifiers(e);
  }
</script>

<svelte:window onkeydowncapture={onKeydown} onkeyupcapture={onKeyup} />

<div class="space-y-2 pt-3">
  <Label for="check-nearest-key" class="text-sm font-medium"
    >가까운 핀 체크 단축키</Label
  >
  <div class="flex gap-2">
    <Button
      id="check-nearest-key"
      aria-label="가까운 핀 체크 단축키: {config.checkNearestKey ||
        '사용 안 함'}"
      variant="outline"
      size="sm"
      class="flex-1 {recording ? 'border-primary' : ''}"
      onclick={start}
      onblur={() => (recording = false)}
    >
      {#if recording}
        {held || '키를 누르세요 (Esc: 취소)'}
      {:else}
        {config.checkNearestKey || '사용 안 함'}
      {/if}
    </Button>
    <Button
      variant="ghost"
      size="sm"
      onclick={() => (config.checkNearestKey = DEFAULT_CHECK_NEAREST_KEY)}
      disabled={config.checkNearestKey === DEFAULT_CHECK_NEAREST_KEY}
    >
      기본값
    </Button>
    <Button
      variant="ghost"
      size="sm"
      onclick={() => (config.checkNearestKey = '')}
      disabled={config.checkNearestKey === ''}
    >
      사용 안 함
    </Button>
  </div>
  <p class="text-xs text-muted-foreground">
    위 버튼을 누르고 원하는 키나 조합(Ctrl, Alt, Shift)을 누르세요. 게임 중에
    누르면 명조 맵스에서 가장 가까운 핀이 체크됩니다. 이 PC의 명조 맵스가 로컬
    연결되어 있어야 하며, 키는 게임에도 입력됩니다.
  </p>
</div>
