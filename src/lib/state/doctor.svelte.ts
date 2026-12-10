// 드라이버 진단 (specs/0014). Windows 전용. Both entry points (the error
// banner and the settings panel) use this one state.
import toast from 'svelte-5-french-toast';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import * as api from '$lib/tauri/api';
import type { DoctorReport } from '$lib/tauri/types';
import { errorBanner } from './tracker.svelte';

class DoctorState {
  running = $state(false);
  report = $state<DoctorReport | null>(null);
  open = $state(false);
}

export const doctor = new DoctorState();

export async function runDoctor() {
  if (doctor.running) return;
  doctor.running = true;
  try {
    doctor.report = await api.runDriverDoctor();
    doctor.open = true;
    if (doctor.report.ok) {
      errorBanner.clear();
    }
  } catch (err) {
    toast.error(`진단 실패: ${err}`);
  } finally {
    doctor.running = false;
  }
}

export async function copyDoctorReport() {
  if (!doctor.report) return;
  try {
    await writeText(doctor.report.reportText);
    toast.success('진단 정보가 클립보드에 복사되었습니다.');
  } catch (err) {
    toast.error('진단 정보 복사에 실패했습니다.');
  }
}
