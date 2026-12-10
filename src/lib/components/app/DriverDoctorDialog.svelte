<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import { Alert, AlertDescription } from '$lib/components/ui/alert';
  import {
    Dialog,
    DialogContent,
    DialogHeader,
    DialogTitle,
    DialogDescription,
    DialogFooter,
  } from '$lib/components/ui/dialog';
  import IconCopy from '~icons/material-symbols/content-copy-outline-rounded';
  import { copyDoctorReport, doctor } from '$lib/state/doctor.svelte';
</script>

<Dialog bind:open={doctor.open}>
  <DialogContent class="max-w-md">
    <DialogHeader>
      <DialogTitle>드라이버 진단 결과</DialogTitle>
      <DialogDescription>
        {doctor.report?.ok ? '문제가 없습니다.' : '문제를 찾았습니다.'}
      </DialogDescription>
    </DialogHeader>

    {#if doctor.report}
      <div class="py-2 space-y-3">
        <Alert variant={doctor.report.ok ? 'default' : 'destructive'}>
          <AlertDescription>{doctor.report.verdict}</AlertDescription>
        </Alert>

        <ul class="space-y-1 text-sm">
          {#each doctor.report.steps as s}
            <li class="flex gap-2">
              <span class={s.ok ? 'text-green-600' : 'text-destructive'}
                >{s.ok ? '✓' : '✗'}</span
              >
              <span class="font-medium">{s.name}</span>
              <span class="text-muted-foreground">{s.detail}</span>
            </li>
          {/each}
        </ul>

        {#if doctor.report.fixed.length > 0}
          <p class="text-xs text-muted-foreground">
            자동 조치: {doctor.report.fixed.join(', ')}
          </p>
        {/if}
      </div>
    {/if}

    <DialogFooter class="gap-2">
      {#if doctor.report && !doctor.report.ok}
        <Button variant="outline" onclick={copyDoctorReport}>
          <IconCopy class="mr-2 h-4 w-4" />
          진단 정보 복사
        </Button>
      {/if}
      <Button onclick={() => (doctor.open = false)}>닫기</Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
