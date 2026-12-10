<script lang="ts">
  // Tauri API 및 플러그인 임포트
  import { exit } from '@tauri-apps/plugin-process';

  // Svelte 및 라이브러리 임포트
  import toast from 'svelte-5-french-toast';
  import { writeText } from '@tauri-apps/plugin-clipboard-manager';
  import { open as openFileDialog } from '@tauri-apps/plugin-dialog';

  // 컴포넌트 임포트 (shadcn-svelte 등)
  import { Button, buttonVariants } from '$lib/components/ui/button';
  import { Label } from '$lib/components/ui/label';
  import { Badge } from '$lib/components/ui/badge';
  import {
    Alert,
    AlertDescription,
    AlertTitle,
  } from '$lib/components/ui/alert';

  // 아이콘 임포트
  import MaterialSymbolsKeyboardArrowDownRounded from '~icons/material-symbols/keyboard-arrow-down-rounded';
  import MaterialSymbolsKeyboardArrowUpRounded from '~icons/material-symbols/keyboard-arrow-up-rounded';
  import IconCopy from '~icons/material-symbols/content-copy-outline-rounded'; // 복사 아이콘
  import IconLan from '~icons/material-symbols/lan-outline-rounded';
  import IconConnection from '~icons/mdi/connection';
  import IconPower from '~icons/mdi/power';
  import IconRestart from '~icons/mdi/restart';
  import IconPlay from '~icons/mdi/play-circle-outline';
  import IconFolder from '~icons/material-symbols/folder-open-outline-rounded';
  import IconStethoscope from '~icons/mdi/stethoscope';

  // 타입 및 유틸리티 임포트
  import type { DoctorReport } from '$lib/tauri/types';
  import * as api from '$lib/tauri/api';
  import { errorBanner, initTracker, tracker } from '$lib/state/tracker.svelte';
  import {
    applyAndRestart as applyConfigAndRestart,
    config,
    saveGamePath,
  } from '$lib/state/config.svelte';
  import { GAME_EXE_NAME, isWindows } from '$lib/platform';
  import { errorText, formatRoomCode } from '$lib/logic/format';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import { Input } from '$lib/components/ui/input';
  import { RadioGroup, RadioGroupItem } from '$lib/components/ui/radio-group';
  import {
    Dialog,
    DialogContent,
    DialogHeader,
    DialogTitle,
    DialogDescription,
    DialogFooter,
  } from '$lib/components/ui/dialog';
  import {
    Tooltip,
    TooltipContent,
    TooltipProvider,
    TooltipTrigger,
  } from '$lib/components/ui/tooltip';

  let settingsExpanded = $state<boolean>(false); // 고급 설정 확장 여부
  const graphicsPresets = [
    { value: '', label: '미지정' },
    { value: 'sd', label: 'SD' },
    { value: 'hd', label: 'HD' },
    { value: 'uhd', label: 'UHD' },
  ];

  // 드라이버 진단 (specs/0014). Windows 전용.
  let doctorRunning = $state(false);
  let doctorReport = $state<DoctorReport | null>(null);
  let showDoctor = $state(false);

  async function runDoctor() {
    if (doctorRunning) return;
    doctorRunning = true;
    try {
      doctorReport = await api.runDriverDoctor();
      showDoctor = true;
      if (doctorReport.ok) {
        errorBanner.clear();
      }
    } catch (err) {
      toast.error(`진단 실패: ${err}`);
    } finally {
      doctorRunning = false;
    }
  }

  async function copyDoctorReport() {
    if (!doctorReport) return;
    try {
      await writeText(doctorReport.reportText);
      toast.success('진단 정보가 클립보드에 복사되었습니다.');
    } catch (err) {
      toast.error('진단 정보 복사에 실패했습니다.');
    }
  }

  // 게임 경로 선택 UI 상태
  let showGamePathPicker = $state(false);
  let gameCandidates = $state<string[]>([]);
  let selectedCandidate = $state('');
  let pickerMode = $state<'launch' | 'save'>('launch');
  let launchScanning = $state(false);

  async function silentAttach() {
    try {
      await api.findAndAttach();
      errorBanner.clear();
      toast.success('자동으로 게임에 연결되었습니다.');
    } catch (err) {}
  }

  async function connectExternal() {
    // toast.promise를 사용하여 비동기 작업의 상태를 사용자에게 보여줍니다.
    const promise = api.restartExternal(); // 새 Tauri 커맨드 호출

    toast.promise(promise, {
      loading: '외부 공유방 생성 및 연결 중...',
      success: (roomCode) => `연결 성공! 방 코드: ${roomCode}`,
      error: (err) => {
        console.error('External connection failed:', err);
        return `방 생성 실패: ${err}`;
      },
    });
  }

  async function copyCodeToClipboard() {
    if (!tracker.globalState.externalConnectionCode) return;
    try {
      await writeText(tracker.globalState.externalConnectionCode);
      toast.success('방 코드가 클립보드에 복사되었습니다.');
    } catch (err) {
      console.error('Failed to copy code: ', err);
      toast.error('방 코드 복사에 실패했습니다.');
    }
  }

  // 게임 연결 폴링
  $effect(() => {
    let intervalId: ReturnType<typeof setInterval> | undefined;

    // 자동 연결 기능이 활성화되어 있고, 게임이 연결되지 않았을 때만 인터벌 시작
    if (config.autoAttachEnabled && tracker.globalState.procState === 0) {
      intervalId = setInterval(() => {
        if (tracker.globalState.procState === 0) {
          silentAttach();
        }
      }, 5000); // 5초
    }

    // 이 effect가 다시 실행되기 전이나 컴포넌트가 사라질 때 기존 인터벌 정리
    return () => {
      if (intervalId) {
        clearInterval(intervalId);
      }
    };
  });

  // --- 초기화 및 설정 로드 ---
  $effect(() => initTracker());

  // 오류 타이머: 오류 수신 시점부터 초 단위로 경과 시간 추적, 60초 후 자동 숨김
  $effect(() => {
    const updated = errorBanner.lastUpdated;
    if (!updated) return;

    errorBanner.elapsed = 0;
    const interval = setInterval(() => {
      errorBanner.elapsed = Math.floor((Date.now() - updated) / 1000);
    }, 1000);

    return () => clearInterval(interval);
  });

  // --- 이벤트 핸들러 ---
  async function attach(event: Event) {
    event.preventDefault();
    toast.promise(api.findAndAttach(), {
      loading: '게임 프로세스 찾는 중...',
      success: () => {
        errorBanner.clear();
        return '게임에 성공적으로 연결되었습니다.';
      },
      error: (err) => {
        console.error('Attach failed:', err);
        return `게임 연결 실패: ${errorText(err)}`;
      },
    });
  }

  async function launchGame() {
    if (config.savedGamePath) {
      doLaunch(config.savedGamePath);
      return;
    }
    await openGamePathPicker('launch');
  }

  async function openGamePathPicker(mode: 'launch' | 'save') {
    launchScanning = true;
    try {
      const candidates = await api.scanGameCandidates();
      gameCandidates = candidates;
      selectedCandidate = candidates[0] ?? '';
      pickerMode = mode;
      if (candidates.length === 0) {
        await pickCustomPath(mode);
      } else {
        showGamePathPicker = true;
      }
    } catch (err) {
      toast.error(`경로 탐색 실패: ${err}`);
    } finally {
      launchScanning = false;
    }
  }

  async function pickCustomPath(mode: 'launch' | 'save') {
    const selected = await openFileDialog({
      title: `게임 실행 파일 선택 (${GAME_EXE_NAME})`,
      filters: [{ name: GAME_EXE_NAME, extensions: ['exe'] }],
    });
    if (!selected) return;
    const path = Array.isArray(selected) ? selected[0] : selected;
    const filename = path.split(/[\\/]/).pop() ?? '';
    if (filename !== GAME_EXE_NAME) {
      toast.error(`${GAME_EXE_NAME} 파일을 선택해주세요.`);
      return;
    }
    showGamePathPicker = false;
    if (mode === 'launch') {
      doLaunch(path);
    } else {
      await saveGamePath(path);
    }
  }

  async function confirmPickerSelection() {
    showGamePathPicker = false;
    if (pickerMode === 'launch') {
      doLaunch(selectedCandidate);
    } else {
      await saveGamePath(selectedCandidate);
    }
  }

  function doLaunch(path: string) {
    const promise = api.launchAndAttach(path);
    promise
      .then(() => {
        config.savedGamePath = path;
        errorBanner.clear();
      })
      .catch(() => {});
    toast.promise(promise, {
      loading: '게임 실행 중... (최대 60초 소요)',
      success: '게임 실행됨!',
      error: (err) => `게임 실행 실패: ${errorText(err)}`,
    });
  }

  async function applyAndRestart(event: Event) {
    event.preventDefault();
    applyConfigAndRestart();
  }

  async function quit() {
    await exit(0);
  }

  let formattedConnectionCode = $derived(
    formatRoomCode(tracker.globalState.externalConnectionCode),
  );
</script>

<main class="container max-w-xl mx-auto py-6 px-4 space-y-6">
  <TooltipProvider>
    <div class="space-y-4 p-4 border rounded-lg bg-background shadow-sm">
      <div class="flex items-center justify-between pb-2 border-b">
        <h1 class="text-xl font-semibold">명조 맵스 트래커</h1>
        <div class="flex items-center space-x-2">
          <Tooltip>
            <TooltipTrigger
              class={buttonVariants({
                variant: 'ghost',
                size: 'icon',
                class: 'rounded-full',
              })}
              onclick={connectExternal}
              aria-label="외부 공유방 연결"
            >
              <IconLan class="h-5 w-5" />
            </TooltipTrigger>

            <TooltipContent>
              <p>외부 공유방 생성/연결</p>
            </TooltipContent>
          </Tooltip>

          {#if tracker.appVersion}
            <Badge variant="outline">v{tracker.appVersion}</Badge>
          {/if}
        </div>
      </div>

      <div class="grid grid-cols-2 gap-2">
        <div
          class={`flex items-center gap-2 rounded-md px-3 py-2 text-sm font-medium ${tracker.globalState.procState === 0 ? 'bg-red-500/10 text-red-500' : 'bg-green-500/10 text-green-600 dark:text-green-400'}`}
        >
          <div
            class={`w-2 h-2 rounded-full flex-shrink-0 ${tracker.globalState.procState === 0 ? 'bg-red-500' : 'bg-green-500'}`}
          ></div>
          {tracker.globalState.procState === 0 ? '게임 미연결' : '게임 연결됨'}
          {#if tracker.globalState.procState === 1 && tracker.globalState.activeOffsetName}
            <Badge variant="secondary" class="ml-auto text-xs"
              >{tracker.globalState.activeOffsetName}</Badge
            >
          {/if}
          {#if config.autoAttachEnabled && tracker.globalState.procState === 0}
            <IconRestart class="ml-auto h-3.5 w-3.5 animate-reverse-spin" />
          {/if}
        </div>

        <div
          class={`flex items-center gap-2 rounded-md px-3 py-2 text-sm font-medium ${tracker.globalState.serverState === 0 ? 'bg-red-500/10 text-red-500' : 'bg-green-500/10 text-green-600 dark:text-green-400'}`}
        >
          <div
            class={`w-2 h-2 rounded-full flex-shrink-0 ${tracker.globalState.serverState === 0 ? 'bg-red-500' : 'bg-green-500'}`}
          ></div>
          {tracker.globalState.serverState === 0 ? '서버 비활성' : '서버 활성'}
        </div>
      </div>

      {#if tracker.globalState.externalConnectionCode}
        <div
          class="flex items-center gap-2 rounded-md bg-muted px-3 py-2 text-sm"
        >
          <IconConnection class="h-4 w-4 text-muted-foreground shrink-0" />
          <span class="text-muted-foreground">공유방 코드</span>
          <Badge
            variant="secondary"
            class="ml-auto font-mono text-base cursor-pointer hover:bg-primary/20"
            onclick={copyCodeToClipboard}
            title="클릭하여 복사"
          >
            {formattedConnectionCode}
            <IconCopy class="ml-1.5 h-3.5 w-3.5" />
          </Badge>
        </div>
      {/if}

      {#if tracker.globalState.procState === 1 && tracker.location}
        <div class="grid grid-cols-3 gap-2 text-sm text-center">
          <div class="bg-muted rounded-md py-2">
            <p class="text-xs text-muted-foreground mb-0.5">X</p>
            <p class="font-mono font-medium">
              {Math.round(tracker.location.x / 100)}
            </p>
          </div>
          <div class="bg-muted rounded-md py-2">
            <p class="text-xs text-muted-foreground mb-0.5">Y</p>
            <p class="font-mono font-medium">
              {Math.round(tracker.location.y / 100)}
            </p>
          </div>
          <div class="bg-muted rounded-md py-2">
            <p class="text-xs text-muted-foreground mb-0.5">Z</p>
            <p class="font-mono font-medium">
              {Math.round(tracker.location.z / 100)}
            </p>
          </div>
        </div>
      {/if}

      <div class="flex gap-2 pt-2">
        {#if tracker.globalState.procState === 0}
          <Button class="flex-1" onclick={launchGame} disabled={launchScanning}>
            <IconPlay class="mr-2 h-4 w-4" />
            {launchScanning ? '경로 탐색 중...' : '게임 실행'}
          </Button>
        {/if}
        <Button
          class="flex-1"
          variant={tracker.globalState.procState === 1 ? 'outline' : 'default'}
          onclick={attach}
        >
          <IconConnection class="mr-2 h-4 w-4" />
          {tracker.globalState.procState === 1 ? '재연결' : '게임 연결'}
        </Button>
        <Button variant="destructive" class="flex-1" onclick={quit}>
          <IconPower class="mr-2 h-4 w-4" />
          종료
        </Button>
      </div>
    </div>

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
          {#if errorBanner.show}
            <Alert variant="destructive">
              <AlertTitle>트래커 오류 ({errorBanner.elapsed}초)</AlertTitle>
              <AlertDescription>{errorBanner.message}</AlertDescription>
              {#if isWindows && errorBanner.isDriverError}
                <Button
                  variant="outline"
                  size="sm"
                  class="mt-2"
                  onclick={runDoctor}
                  disabled={doctorRunning}
                >
                  <IconStethoscope class="mr-2 h-4 w-4" />
                  {doctorRunning ? '진단 중...' : '드라이버 진단 및 자동 해결'}
                </Button>
              {/if}
            </Alert>
          {:else}
            <div class="text-sm text-muted-foreground p-3 bg-muted rounded-md">
              현재 보고된 트래커 오류 없음
            </div>
          {/if}

          <div class="flex items-center space-x-2 pt-3">
            <Checkbox
              id="auto-attach"
              bind:checked={config.autoAttachEnabled}
            />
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
              disabled={launchScanning}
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
              게임 실행 시 -krqlv 인자로 전달됩니다. 게임에서 쓰는 그래픽
              프리셋과 맞춰주세요.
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
              <Label class="text-sm font-medium">드라이버 진단</Label>
              <Button
                variant="outline"
                size="sm"
                class="w-full"
                onclick={runDoctor}
                disabled={doctorRunning}
              >
                <IconStethoscope class="mr-2 h-4 w-4" />
                {doctorRunning ? '진단 중...' : '드라이버 진단 및 자동 해결'}
              </Button>
              <p class="text-xs text-muted-foreground">
                위치가 잡히지 않을 때 드라이버 상태를 확인하고, 고칠 수 있는
                문제는 자동으로 고칩니다.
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
  </TooltipProvider>
</main>

<Dialog bind:open={showGamePathPicker}>
  <DialogContent class="max-w-md">
    <DialogHeader>
      <DialogTitle>게임 경로 선택</DialogTitle>
      <DialogDescription>
        실행할 게임 경로를 선택하거나 직접 지정하세요.
      </DialogDescription>
    </DialogHeader>

    <div class="py-2 space-y-2">
      {#if gameCandidates.length > 0}
        <RadioGroup bind:value={selectedCandidate} class="gap-2">
          {#each gameCandidates as candidate}
            <label
              for={candidate}
              class="flex items-center gap-3 rounded-md border px-3 py-2.5 cursor-pointer transition-colors hover:bg-accent {selectedCandidate ===
              candidate
                ? 'border-primary bg-primary/5'
                : 'border-border'}"
            >
              <RadioGroupItem value={candidate} id={candidate} />
              <span class="font-mono text-xs break-all">{candidate}</span>
            </label>
          {/each}
        </RadioGroup>
      {:else}
        <p class="text-sm text-muted-foreground py-1">
          자동으로 탐지된 경로가 없습니다.
        </p>
      {/if}

      <div class="relative py-2">
        <div class="absolute inset-0 flex items-center">
          <span class="w-full border-t"></span>
        </div>
        <div class="relative flex justify-center">
          <span class="bg-background px-2 text-xs text-muted-foreground"
            >또는</span
          >
        </div>
      </div>

      <Button
        variant="outline"
        class="w-full"
        onclick={() => pickCustomPath(pickerMode)}
      >
        <IconFolder class="mr-2 h-4 w-4" />
        직접 선택...
      </Button>
    </div>

    <DialogFooter class="gap-2">
      <Button variant="outline" onclick={() => (showGamePathPicker = false)}
        >취소</Button
      >
      <Button disabled={!selectedCandidate} onclick={confirmPickerSelection}>
        {pickerMode === 'launch' ? '선택 후 실행' : '저장'}
      </Button>
    </DialogFooter>
  </DialogContent>
</Dialog>

<Dialog bind:open={showDoctor}>
  <DialogContent class="max-w-md">
    <DialogHeader>
      <DialogTitle>드라이버 진단 결과</DialogTitle>
      <DialogDescription>
        {doctorReport?.ok ? '문제가 없습니다.' : '문제를 찾았습니다.'}
      </DialogDescription>
    </DialogHeader>

    {#if doctorReport}
      <div class="py-2 space-y-3">
        <Alert variant={doctorReport.ok ? 'default' : 'destructive'}>
          <AlertDescription>{doctorReport.verdict}</AlertDescription>
        </Alert>

        <ul class="space-y-1 text-sm">
          {#each doctorReport.steps as s}
            <li class="flex gap-2">
              <span class={s.ok ? 'text-green-600' : 'text-destructive'}
                >{s.ok ? '✓' : '✗'}</span
              >
              <span class="font-medium">{s.name}</span>
              <span class="text-muted-foreground">{s.detail}</span>
            </li>
          {/each}
        </ul>

        {#if doctorReport.fixed.length > 0}
          <p class="text-xs text-muted-foreground">
            자동 조치: {doctorReport.fixed.join(', ')}
          </p>
        {/if}
      </div>
    {/if}

    <DialogFooter class="gap-2">
      {#if doctorReport && !doctorReport.ok}
        <Button variant="outline" onclick={copyDoctorReport}>
          <IconCopy class="mr-2 h-4 w-4" />
          진단 정보 복사
        </Button>
      {/if}
      <Button onclick={() => (showDoctor = false)}>닫기</Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
