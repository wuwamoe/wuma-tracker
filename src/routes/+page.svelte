<script lang="ts">
  import toast from 'svelte-5-french-toast';
  import { TooltipProvider } from '$lib/components/ui/tooltip';
  import * as api from '$lib/tauri/api';
  import { errorBanner, initTracker, tracker } from '$lib/state/tracker.svelte';
  import { config } from '$lib/state/config.svelte';
  import StatusCard from '$lib/components/app/StatusCard.svelte';
  import SettingsPanel from '$lib/components/app/SettingsPanel.svelte';
  import GamePathPickerDialog from '$lib/components/app/GamePathPickerDialog.svelte';
  import DriverDoctorDialog from '$lib/components/app/DriverDoctorDialog.svelte';

  async function silentAttach() {
    try {
      await api.findAndAttach();
      errorBanner.clear();
      toast.success('자동으로 게임에 연결되었습니다.');
    } catch (err) {}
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
</script>

<main class="container max-w-xl mx-auto py-6 px-4 space-y-6">
  <TooltipProvider>
    <StatusCard />

    <SettingsPanel />
  </TooltipProvider>
</main>

<GamePathPickerDialog />

<DriverDoctorDialog />
