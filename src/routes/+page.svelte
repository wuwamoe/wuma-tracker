<script lang="ts">
  // Tauri API 및 플러그인 임포트
  import { exit } from '@tauri-apps/plugin-process';

  // Svelte 및 라이브러리 임포트
  import toast from 'svelte-5-french-toast';
  import { writeText } from '@tauri-apps/plugin-clipboard-manager';

  // 컴포넌트 임포트 (shadcn-svelte 등)
  import { Button, buttonVariants } from '$lib/components/ui/button';
  import { Badge } from '$lib/components/ui/badge';

  // 아이콘 임포트
  import IconCopy from '~icons/material-symbols/content-copy-outline-rounded'; // 복사 아이콘
  import IconLan from '~icons/material-symbols/lan-outline-rounded';
  import IconConnection from '~icons/mdi/connection';
  import IconPower from '~icons/mdi/power';
  import IconRestart from '~icons/mdi/restart';
  import IconPlay from '~icons/mdi/play-circle-outline';

  // 타입 및 유틸리티 임포트
  import * as api from '$lib/tauri/api';
  import { errorBanner, initTracker, tracker } from '$lib/state/tracker.svelte';
  import { config } from '$lib/state/config.svelte';
  import {
    doLaunch,
    gamePath,
    openGamePathPicker,
  } from '$lib/state/game-path.svelte';
  import GamePathPickerDialog from '$lib/components/app/GamePathPickerDialog.svelte';
  import DriverDoctorDialog from '$lib/components/app/DriverDoctorDialog.svelte';
  import SettingsPanel from '$lib/components/app/SettingsPanel.svelte';
  import { errorText, formatRoomCode } from '$lib/logic/format';
  import {
    Tooltip,
    TooltipContent,
    TooltipProvider,
    TooltipTrigger,
  } from '$lib/components/ui/tooltip';

  // 드라이버 진단 (specs/0014). Windows 전용.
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
          <Button
            class="flex-1"
            onclick={launchGame}
            disabled={gamePath.scanning}
          >
            <IconPlay class="mr-2 h-4 w-4" />
            {gamePath.scanning ? '경로 탐색 중...' : '게임 실행'}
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

    <SettingsPanel />
  </TooltipProvider>
</main>

<GamePathPickerDialog />

<DriverDoctorDialog />
