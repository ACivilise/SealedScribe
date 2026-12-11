//! Capacités de la machine utiles au moteur local : cartes graphiques (DXGI), mémoire vive et
//! cœurs du processeur. Sert à choisir où tourne un modèle Whisper (carte graphique ou processeur)
//! et à recommander celui qui convient au PC.

use serde::Serialize;

const MB: u64 = 1_000_000;

/// Mémoire graphique laissée au contexte de calcul (CUDA, Vulkan) et aux autres applications.
const GPU_RESERVED_BYTES: u64 = 700 * MB;
/// Mémoire dédiée sous laquelle une carte AMD ou Intel est un GPU intégré au processeur : DXGI
/// ne lui compte que la petite réserve fixée par le BIOS (128 Mo pour un Intel UHD, souvent
/// 512 Mo pour un AMD Radeon intégré), elle calcule en réalité dans la mémoire vive.
const INTEGRATED_MAX_DEDICATED_BYTES: u64 = 2_000 * MB;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

impl GpuVendor {
    /// Fabricant d'après son identifiant PCI (`DXGI_ADAPTER_DESC1::VendorId`).
    pub fn from_pci_id(id: u32) -> Self {
        match id {
            0x10DE => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vendor: GpuVendor,
    /// Mémoire graphique dédiée, en octets (faible ou nulle pour un GPU intégré).
    pub memory_bytes: u64,
    /// GPU intégré au processeur (AMD ou Intel) : il calcule dans la mémoire vive.
    pub integrated: bool,
}

impl GpuInfo {
    pub fn new(name: String, vendor: GpuVendor, memory_bytes: u64) -> Self {
        let integrated = matches!(vendor, GpuVendor::Amd | GpuVendor::Intel) && memory_bytes < INTEGRATED_MAX_DEDICATED_BYTES;
        Self { name, vendor, memory_bytes, integrated }
    }

    /// Le modèle tient-il dans la mémoire dédiée, à côté de la réserve ?
    fn holds(&self, model_memory_bytes: u64) -> bool {
        model_memory_bytes <= self.memory_bytes.saturating_sub(GPU_RESERVED_BYTES)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub gpus: Vec<GpuInfo>,
    /// Mémoire vive totale, en octets (0 si inconnue).
    pub total_memory_bytes: u64,
    pub physical_cores: usize,
    pub logical_cores: usize,
    /// Instructions AVX2 : conditionnent la vitesse de whisper.cpp sur processeur.
    pub avx2: bool,
}

/// Appareil qui exécute un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Gpu,
    Cpu,
}

/// Build de whisper.cpp qui exécute un modèle : CUDA pour les cartes NVIDIA (le plus rapide),
/// Vulkan pour les cartes AMD et Intel, dédiées ou intégrées.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Cuda,
    Vulkan,
    Cpu,
}

/// Le modèle tient-il dans la mémoire de l'appareil qui l'exécute ?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    Ok,
    /// Tient, mais en prenant une grosse part de la mémoire vive.
    Tight,
    TooBig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub device: Device,
    pub backend: Backend,
    /// Carte qui exécute le modèle (index dans `HardwareProfile::gpus`).
    pub gpu: Option<usize>,
    pub fit: Fit,
}

impl Placement {
    const fn gpu(backend: Backend, index: usize) -> Self {
        Self {
            device: Device::Gpu,
            backend,
            gpu: Some(index),
            fit: Fit::Ok,
        }
    }
}

impl HardwareProfile {
    /// Quelques appels système rapides (pas de processus lancé).
    pub fn detect() -> Self {
        let logical_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let physical_cores = platform::physical_cores().unwrap_or((logical_cores / 2).max(1));
        let profile = Self {
            gpus: platform::gpus(),
            total_memory_bytes: platform::total_memory().unwrap_or(0),
            physical_cores,
            logical_cores,
            avx2: has_avx2(),
        };
        log::info!("[Hardware] {profile:?}");
        profile
    }

    /// Carte retenue par `keep` qui a le plus de mémoire, avec son index dans `gpus`.
    fn largest(&self, keep: impl Fn(&GpuInfo) -> bool) -> Option<(usize, &GpuInfo)> {
        self.gpus.iter().enumerate().filter(|(_, gpu)| keep(gpu)).max_by_key(|(_, gpu)| gpu.memory_bytes)
    }

    /// Carte graphique dédiée principale : la NVIDIA qui a le plus de mémoire, sinon la carte AMD
    /// ou Intel dédiée qui en a le plus. C'est elle qui porte les modèles qui y tiennent.
    pub fn dedicated_gpu(&self) -> Option<&GpuInfo> {
        self.largest(|gpu| gpu.vendor == GpuVendor::Nvidia)
            .or_else(|| self.largest(|gpu| matches!(gpu.vendor, GpuVendor::Amd | GpuVendor::Intel) && !gpu.integrated))
            .map(|(_, gpu)| gpu)
    }

    /// Le modèle tient-il dans la carte dédiée principale ? `None` sans carte dédiée.
    pub fn fits_dedicated_gpu(&self, model_memory_bytes: u64) -> Option<bool> {
        self.dedicated_gpu().map(|gpu| gpu.holds(model_memory_bytes))
    }

    /// Où exécuter un modèle, du plus rapide au plus lent :
    /// 1. la carte NVIDIA (CUDA) s'il tient dans sa mémoire ;
    /// 2. la carte AMD ou Intel dédiée (Vulkan) s'il tient dans sa mémoire ;
    /// 3. le GPU intégré (Vulkan), qui calcule dans la mémoire vive : environ 3 fois plus rapide
    ///    que le processeur sur un Intel UHD de 11e génération ;
    /// 4. le processeur.
    ///
    /// Les GPU intégrés et le processeur laissent au moins la moitié de la mémoire vive au reste du PC.
    pub fn place(&self, model_memory_bytes: u64) -> Placement {
        if let Some((index, gpu)) = self.largest(|gpu| gpu.vendor == GpuVendor::Nvidia) {
            if gpu.holds(model_memory_bytes) {
                return Placement::gpu(Backend::Cuda, index);
            }
        }
        if let Some((index, gpu)) = self.largest(|gpu| matches!(gpu.vendor, GpuVendor::Amd | GpuVendor::Intel) && !gpu.integrated) {
            if gpu.holds(model_memory_bytes) {
                return Placement::gpu(Backend::Vulkan, index);
            }
        }
        let total = self.total_memory_bytes;
        if let Some((index, _)) = self.largest(|gpu| gpu.integrated) {
            // Mémoire inconnue : pas de GPU intégré, dont la mémoire est celle du PC.
            if total > 0 && model_memory_bytes <= total / 2 {
                return Placement::gpu(Backend::Vulkan, index);
            }
        }
        let fit = if total == 0 || model_memory_bytes <= total / 2 {
            Fit::Ok // mémoire inconnue : on ne bloque pas
        } else if model_memory_bytes <= total / 4 * 3 {
            Fit::Tight
        } else {
            Fit::TooBig
        };
        Placement {
            device: Device::Cpu,
            backend: Backend::Cpu,
            gpu: None,
            fit,
        }
    }
}

fn has_avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

#[cfg(windows)]
mod platform {
    use super::{GpuInfo, GpuVendor};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformation, GlobalMemoryStatusEx, RelationProcessorCore, MEMORYSTATUSEX,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
    };

    /// Cartes graphiques vues par DXGI, toutes marques. Contrairement à WMI
    /// (`Win32_VideoController.AdapterRAM`, plafonné à 4 Go), la mémoire est exacte.
    pub fn gpus() -> Vec<GpuInfo> {
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return Vec::new();
        };
        let mut gpus = Vec::new();
        // EnumAdapters1 échoue (DXGI_ERROR_NOT_FOUND) après le dernier adaptateur.
        for index in 0u32.. {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else { break };
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
            // Pilote d'affichage de base Microsoft (rendu logiciel) : pas une vraie carte.
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            gpus.push(GpuInfo::new(
                String::from_utf16_lossy(&desc.Description[..len]).trim().to_string(),
                GpuVendor::from_pci_id(desc.VendorId),
                desc.DedicatedVideoMemory as u64,
            ));
        }
        gpus
    }

    pub fn total_memory() -> Option<u64> {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        Some(status.ullTotalPhys)
    }

    /// Cœurs physiques (un processeur hybride compte ses cœurs P et E).
    pub fn physical_cores() -> Option<usize> {
        let item = std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
        let mut len = 0u32;
        // Premier appel : il échoue en donnant la taille nécessaire.
        let _ = unsafe { GetLogicalProcessorInformation(None, &mut len) };
        let count = len as usize / item;
        if count == 0 {
            return None;
        }
        let mut infos = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); count];
        unsafe { GetLogicalProcessorInformation(Some(infos.as_mut_ptr()), &mut len) }.ok()?;
        let cores = infos
            .iter()
            .take(len as usize / item)
            .filter(|info| info.Relationship == RelationProcessorCore)
            .count();
        (cores > 0).then_some(cores)
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn gpus() -> Vec<super::GpuInfo> {
        Vec::new()
    }

    pub fn total_memory() -> Option<u64> {
        None
    }

    pub fn physical_cores() -> Option<usize> {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn gpu(name: &str, vendor: GpuVendor, memory_bytes: u64) -> GpuInfo {
        GpuInfo::new(name.to_string(), vendor, memory_bytes)
    }

    /// Profil de test : un iGPU Intel, une carte NVIDIA (`vram` octets, aucune si 0), `ram`
    /// octets de mémoire vive.
    pub(crate) fn profile(vram: u64, ram: u64, cores: usize) -> HardwareProfile {
        let mut gpus = vec![gpu("Intel(R) UHD Graphics", GpuVendor::Intel, 128 * MB)];
        if vram > 0 {
            gpus.push(gpu("NVIDIA GeForce RTX", GpuVendor::Nvidia, vram));
        }
        HardwareProfile {
            gpus,
            total_memory_bytes: ram,
            physical_cores: cores,
            logical_cores: cores * 2,
            avx2: true,
        }
    }

    /// Profil sans carte graphique du tout.
    fn no_gpu(ram: u64) -> HardwareProfile {
        HardwareProfile { gpus: Vec::new(), ..profile(0, ram, 8) }
    }

    #[test]
    fn vendor_comes_from_the_pci_id() {
        assert_eq!(GpuVendor::from_pci_id(0x10DE), GpuVendor::Nvidia);
        assert_eq!(GpuVendor::from_pci_id(0x1002), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_pci_id(0x8086), GpuVendor::Intel);
        assert_eq!(GpuVendor::from_pci_id(0x1414), GpuVendor::Other);
    }

    #[test]
    fn small_amd_and_intel_reserves_are_integrated_gpus() {
        assert!(gpu("Intel(R) UHD Graphics", GpuVendor::Intel, 128 * MB).integrated);
        assert!(gpu("AMD Radeon(TM) Graphics", GpuVendor::Amd, 512 * MB).integrated);
        assert!(!gpu("AMD Radeon RX 7600", GpuVendor::Amd, 8 * GB).integrated);
        assert!(!gpu("Intel(R) Arc(TM) A770", GpuVendor::Intel, 16 * GB).integrated);
        assert!(!gpu("NVIDIA GeForce MX450", GpuVendor::Nvidia, 2 * GB - 1).integrated);
    }

    #[test]
    fn dedicated_gpu_prefers_nvidia_then_the_largest_dedicated_card() {
        let mut hw = profile(4 * GB, 32 * GB, 8);
        assert_eq!(hw.dedicated_gpu().unwrap().memory_bytes, 4 * GB);
        hw.gpus.push(gpu("NVIDIA eGPU", GpuVendor::Nvidia, 12 * GB));
        assert_eq!(hw.dedicated_gpu().unwrap().name, "NVIDIA eGPU");

        let mut amd = profile(0, 32 * GB, 8);
        assert!(amd.dedicated_gpu().is_none(), "un iGPU n'est pas une carte dédiée");
        amd.gpus.push(gpu("AMD Radeon RX 7600", GpuVendor::Amd, 8 * GB));
        assert_eq!(amd.dedicated_gpu().unwrap().name, "AMD Radeon RX 7600");
        assert_eq!(amd.fits_dedicated_gpu(5 * GB), Some(true));
        assert_eq!(amd.fits_dedicated_gpu(8 * GB), Some(false));
        assert_eq!(profile(0, 32 * GB, 8).fits_dedicated_gpu(GB), None);
    }

    #[test]
    fn a_model_goes_on_the_nvidia_card_with_cuda_when_it_fits_beside_the_reserve() {
        let hw = profile(4 * GB, 32 * GB, 8);
        let placement = hw.place(1_600 * MB);
        assert_eq!(placement, Placement::gpu(Backend::Cuda, 1));
        assert_eq!(hw.place(4 * GB - GPU_RESERVED_BYTES).backend, Backend::Cuda);
    }

    #[test]
    fn too_big_for_the_nvidia_card_it_goes_on_the_integrated_gpu() {
        let hw = profile(4 * GB, 32 * GB, 8);
        assert_eq!(hw.place(3_600 * MB), Placement::gpu(Backend::Vulkan, 0));
    }

    #[test]
    fn amd_and_intel_dedicated_cards_use_vulkan() {
        let mut hw = profile(0, 32 * GB, 8);
        hw.gpus.push(gpu("AMD Radeon RX 7600", GpuVendor::Amd, 8 * GB));
        assert_eq!(hw.place(3 * GB), Placement::gpu(Backend::Vulkan, 1));
        // Trop gros pour la carte : GPU intégré.
        assert_eq!(hw.place(9 * GB), Placement::gpu(Backend::Vulkan, 0));
    }

    #[test]
    fn the_integrated_gpu_keeps_half_of_the_ram_for_the_pc() {
        let hw = profile(0, 16 * GB, 8);
        assert_eq!(hw.place(2 * GB), Placement::gpu(Backend::Vulkan, 0));
        let placement = hw.place(10 * GB);
        assert_eq!((placement.device, placement.backend, placement.fit), (Device::Cpu, Backend::Cpu, Fit::Tight));
    }

    #[test]
    fn without_gpu_the_fit_depends_on_the_ram() {
        let hw = no_gpu(16 * GB);
        assert_eq!(
            hw.place(2 * GB),
            Placement { device: Device::Cpu, backend: Backend::Cpu, gpu: None, fit: Fit::Ok }
        );
        assert_eq!(hw.place(10 * GB).fit, Fit::Tight);
        assert_eq!(hw.place(13 * GB).fit, Fit::TooBig);
    }

    #[test]
    fn unknown_ram_never_blocks_a_model_but_skips_the_integrated_gpu() {
        let placement = profile(0, 0, 4).place(3 * GB);
        assert_eq!((placement.device, placement.fit), (Device::Cpu, Fit::Ok));
    }

    #[test]
    fn detection_returns_a_usable_profile() {
        let hw = HardwareProfile::detect();
        println!("{hw:#?}"); // visible avec `cargo test detection -- --nocapture`
        assert!(hw.logical_cores >= 1);
        assert!(hw.physical_cores >= 1 && hw.physical_cores <= hw.logical_cores);
        #[cfg(windows)]
        assert!(hw.total_memory_bytes > 0);
    }

    #[test]
    fn profile_is_serialized_in_camel_case() {
        let json = serde_json::to_value(profile(4 * GB, 32 * GB, 8)).unwrap();
        assert_eq!(json["gpus"][1]["vendor"], "nvidia");
        assert!(json["gpus"][1]["memoryBytes"].is_number());
        assert_eq!(json["gpus"][0]["integrated"], true);
        assert!(json["totalMemoryBytes"].is_number());
        assert_eq!(serde_json::to_value(Fit::TooBig).unwrap(), "tooBig");
        assert_eq!(serde_json::to_value(Device::Gpu).unwrap(), "gpu");
        assert_eq!(serde_json::to_value(Backend::Vulkan).unwrap(), "vulkan");
    }
}
