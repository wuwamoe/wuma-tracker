<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import {
    Alert,
    AlertDescription,
    AlertTitle,
  } from '$lib/components/ui/alert';
  import IconStethoscope from '~icons/mdi/stethoscope';
  import { isWindows } from '$lib/platform';
  import { errorBanner } from '$lib/state/tracker.svelte';
  import { doctor, runDoctor } from '$lib/state/doctor.svelte';
</script>

<!-- QUIRK(WUMA-79): lives inside the collapsed settings panel, so a new
     error is not visible until the panel is opened. -->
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
        disabled={doctor.running}
      >
        <IconStethoscope class="mr-2 h-4 w-4" />
        {doctor.running ? '진단 중...' : '드라이버 진단 및 자동 해결'}
      </Button>
    {/if}
  </Alert>
{:else}
  <div class="text-sm text-muted-foreground p-3 bg-muted rounded-md">
    현재 보고된 트래커 오류 없음
  </div>
{/if}
