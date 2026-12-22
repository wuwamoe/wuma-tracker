<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import { Label } from '$lib/components/ui/label';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import { Input } from '$lib/components/ui/input';
  import { RadioGroup, RadioGroupItem } from '$lib/components/ui/radio-group';
  import MaterialSymbolsKeyboardArrowDownRounded from '~icons/material-symbols/keyboard-arrow-down-rounded';
  import MaterialSymbolsKeyboardArrowUpRounded from '~icons/material-symbols/keyboard-arrow-up-rounded';
  import IconRestart from '~icons/mdi/restart';
  import IconFolder from '~icons/material-symbols/folder-open-outline-rounded';
  import IconStethoscope from '~icons/mdi/stethoscope';
  import { isWindows } from '$lib/platform';
  import {
    applyAndRestart as applyConfigAndRestart,
    config,
  } from '$lib/state/config.svelte';
  import { doctor, runDoctor } from '$lib/state/doctor.svelte';
  import { gamePath, openGamePathPicker } from '$lib/state/game-path.svelte';
  import ErrorBanner from './ErrorBanner.svelte';

  let settingsExpanded = $state<boolean>(false); // 고급 설정 확장 여부
  const graphicsPresets = [
    { value: '', label: '미지정' },
    { value: 'sd', label: 'SD' },
    { value: 'hd', label: 'HD' },
    { value: 'uhd', label: 'UHD' },
  ];

  const functionKeys = Array.from({ length: 12 }, (_, i) => `F${i + 1}`);

  async function applyAndRestart(event: Event) {
    event.preventDefault();
    applyConfigAndRestart();
  }
</script>

<div class="space-y-4">
  <Button
    variant="ghost"
    class="w-full justify-between text-left px-3 py-2 border rounded-lg"
    onclick={() => (settingsExpanded = !settingsExpanded)}
    aria-expanded={settingsExpanded}
    aria-controls="advanced-settings"
  >
    고급 설정
    {#if settingsExpanded}
      <MaterialSymbolsKeyboardArrowUpRounded class="h-5 w-5" />
    {:else}
      <MaterialSymbolsKeyboardArrowDownRounded class="h-5 w-5" />
    {/if}
  </Button>

  {#if settingsExpanded}
    <div
      id="advanced-settings"
      class="space-y-4 p-4 border rounded-lg bg-background shadow-sm"
    >
      <ErrorBanner />

      <div class="flex items-center space-x-2 pt-3">
        <Checkbox id="auto-attach" bind:checked={config.autoAttachEnabled} />
        <Label for="auto-attach" class="font-normal cursor-pointer">
          게임 자동 연결
        </Label>
      </div>

      <div class="flex items-center space-x-2 pt-3">
        <Checkbox id="start-in-tray" bind:checked={config.startInTray} />
        <Label for="start-in-tray" class="font-normal cursor-pointer">
          트레이 상태로 시작 (윈도우 숨김)
        </Label>
      </div>

      <div class="flex items-center space-x-2 pt-3">
        <Checkbox id="exit-with-game" bind:checked={config.exitWithGame} />
        <Label for="exit-with-game" class="font-normal cursor-pointer">
          게임 종료 시 트래커도 함께 종료
        </Label>
      </div>

      <div class="space-y-2 pt-3">
        <Label class="text-sm font-medium">게임 경로</Label>
        {#if config.savedGamePath}
          <p class="text-xs font-mono text-muted-foreground break-all">
            {config.savedGamePath}
          </p>
        {:else}
          <p class="text-xs text-muted-foreground">저장된 경로 없음</p>
        {/if}
        <Button
          variant="outline"
          size="sm"
          class="w-full"
          onclick={() => openGamePathPicker('save')}
          disabled={gamePath.scanning}
        >
          <IconFolder class="mr-2 h-4 w-4" />
          경로 {config.savedGamePath ? '변경' : '설정'}
        </Button>
      </div>

      <div class="space-y-2 pt-3">
        <Label class="text-sm font-medium">그래픽 프리셋</Label>
        <RadioGroup
          bind:value={config.graphicsPreset}
          class="grid grid-cols-4 gap-2"
        >
          {#each graphicsPresets as preset}
            <label
              for="preset-{preset.value || 'none'}"
              class="flex items-center justify-center gap-2 rounded-md border px-2 py-1.5 text-sm cursor-pointer transition-colors hover:bg-accent {config.graphicsPreset ===
              preset.value
                ? 'border-primary bg-primary/5'
                : 'border-border'}"
            >
              <RadioGroupItem
                value={preset.value}
                id="preset-{preset.value || 'none'}"
              />
              {preset.label}
            </label>
          {/each}
        </RadioGroup>
        <p class="text-xs text-muted-foreground">
          게임 실행 시 -krqlv 인자로 전달됩니다. 게임에서 쓰는 그래픽 프리셋과
          맞춰주세요.
        </p>
      </div>

      <div class="space-y-2 pt-3">
        <Label for="launch-args" class="text-sm font-medium"
          >추가 실행 인자 (선택)</Label
        >
        <Input
          id="launch-args"
          bind:value={config.launchArgs}
          placeholder="공백으로 구분"
        />
        <p class="text-xs text-muted-foreground">
          게임 실행 시 함께 전달할 명령 인자입니다. 비워두면 추가 인자 없이
          실행됩니다.
        </p>
      </div>

      {#if isWindows}
        <div class="space-y-2 pt-3">
          <Label for="check-nearest-key" class="text-sm font-medium"
            >가까운 핀 체크 단축키</Label
          >
          <select
            id="check-nearest-key"
            bind:value={config.checkNearestKey}
            class="border-input bg-background h-9 w-full rounded-md border px-3 text-sm"
          >
            <option value="">사용 안 함</option>
            {#each functionKeys as key}
              <option value={key}>{key}</option>
            {/each}
          </select>
          <p class="text-xs text-muted-foreground">
            게임 중에 누르면 명조 맵스에서 가장 가까운 핀이 체크됩니다. 이 PC의
            명조 맵스가 로컬 연결되어 있어야 합니다. 키는 게임에도 입력됩니다.
          </p>
        </div>
      {/if}

      {#if isWindows}
        <div class="space-y-2 pt-3">
          <Label class="text-sm font-medium">드라이버 진단</Label>
          <Button
            variant="outline"
            size="sm"
            class="w-full"
            onclick={runDoctor}
            disabled={doctor.running}
          >
            <IconStethoscope class="mr-2 h-4 w-4" />
            {doctor.running ? '진단 중...' : '드라이버 진단 및 자동 해결'}
          </Button>
          <p class="text-xs text-muted-foreground">
            위치가 잡히지 않을 때 드라이버 상태를 확인하고, 고칠 수 있는 문제는
            자동으로 고칩니다.
          </p>
        </div>
      {/if}

      <Button onclick={applyAndRestart} class="w-full mt-4">
        <IconRestart class="mr-2 h-4 w-4" />
        설정 적용 및 서버 재시작
      </Button>
    </div>
  {/if}
</div>
