<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import { RadioGroup, RadioGroupItem } from '$lib/components/ui/radio-group';
  import {
    Dialog,
    DialogContent,
    DialogHeader,
    DialogTitle,
    DialogDescription,
    DialogFooter,
  } from '$lib/components/ui/dialog';
  import IconFolder from '~icons/material-symbols/folder-open-outline-rounded';
  import {
    confirmPickerSelection,
    gamePath,
    pickCustomPath,
  } from '$lib/state/game-path.svelte';
</script>

<Dialog bind:open={gamePath.open}>
  <DialogContent class="max-w-md">
    <DialogHeader>
      <DialogTitle>게임 경로 선택</DialogTitle>
      <DialogDescription>
        실행할 게임 경로를 선택하거나 직접 지정하세요.
      </DialogDescription>
    </DialogHeader>

    <div class="py-2 space-y-2">
      {#if gamePath.candidates.length > 0}
        <RadioGroup bind:value={gamePath.selected} class="gap-2">
          {#each gamePath.candidates as candidate}
            <label
              for={candidate}
              class="flex items-center gap-3 rounded-md border px-3 py-2.5 cursor-pointer transition-colors hover:bg-accent {gamePath.selected ===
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
        onclick={() => pickCustomPath(gamePath.mode)}
      >
        <IconFolder class="mr-2 h-4 w-4" />
        직접 선택...
      </Button>
    </div>

    <DialogFooter class="gap-2">
      <Button variant="outline" onclick={() => (gamePath.open = false)}
        >취소</Button
      >
      <Button disabled={!gamePath.selected} onclick={confirmPickerSelection}>
        {gamePath.mode === 'launch' ? '선택 후 실행' : '저장'}
      </Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
