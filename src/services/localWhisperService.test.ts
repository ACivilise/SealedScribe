import { describe, expect, it } from 'vitest';
import { dedicatedGpu, formatBytes, formatMemory, integratedGpu, type HardwareProfile } from './localWhisperService';

const hardware = (gpus: HardwareProfile['gpus']): HardwareProfile => ({
  gpus,
  totalMemoryBytes: 34_065_952_768,
  physicalCores: 8,
  logicalCores: 16,
  avx2: true,
});

const uhd = { name: 'Intel(R) UHD Graphics', vendor: 'intel', memoryBytes: 134_217_728, integrated: true } as const;

describe('dedicatedGpu', () => {
  it('préfère la carte NVIDIA qui a le plus de mémoire', () => {
    const hw = hardware([
      uhd,
      { name: 'AMD Radeon RX 7900', vendor: 'amd', memoryBytes: 24e9, integrated: false },
      { name: 'NVIDIA GeForce RTX 3050 Ti Laptop GPU', vendor: 'nvidia', memoryBytes: 4_157_603_840, integrated: false },
      { name: 'NVIDIA eGPU', vendor: 'nvidia', memoryBytes: 12_000_000_000, integrated: false },
    ]);
    expect(dedicatedGpu(hw)?.name).toBe('NVIDIA eGPU');
  });

  it('sans NVIDIA, prend la carte AMD ou Intel dédiée, jamais un GPU intégré', () => {
    const amd = { name: 'AMD Radeon RX 7600', vendor: 'amd', memoryBytes: 8e9, integrated: false } as const;
    expect(dedicatedGpu(hardware([uhd, amd]))?.name).toBe('AMD Radeon RX 7600');
    expect(dedicatedGpu(hardware([uhd]))).toBeUndefined();
  });

  it('sur Mac, prend le GPU de la puce Apple', () => {
    const m2 = { name: 'Apple M2 GPU', vendor: 'apple', memoryBytes: 10e9, integrated: false } as const;
    expect(dedicatedGpu(hardware([m2]))?.name).toBe('Apple M2 GPU');
  });
});

describe('integratedGpu', () => {
  it('trouve le GPU intégré', () => {
    expect(integratedGpu(hardware([uhd]))?.name).toBe('Intel(R) UHD Graphics');
    expect(integratedGpu(hardware([]))).toBeUndefined();
  });
});

describe('formatMemory', () => {
  it('arrondit au Go binaire, comme Windows', () => {
    // Espace insécable entre le nombre et l'unité, comme formatBytes.
    expect(formatMemory(34_065_952_768, 'en-US')).toBe('32 GB');
    expect(formatMemory(4_157_603_840, 'fr-FR')).toBe('4 Go');
    expect(formatMemory(0, 'en-US')).toBe('1 GB');
  });

  it('reste distinct de formatBytes (tailles de téléchargement en Go décimaux)', () => {
    expect(formatBytes(4_157_603_840, 'en-US')).toBe('4.2 GB');
  });
});
