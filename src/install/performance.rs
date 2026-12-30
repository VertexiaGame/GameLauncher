use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

use sysinfo::{
    CpuRefreshKind, DiskKind, DiskRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System,
};
use wgpu::{DeviceType, Instance, InstanceDescriptor};

const GIB: f64 = (1_u64 << 30) as f64;

pub fn report_path(destination: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    let launcher = destination.ancestors().nth(3).expect("launcher app bundle");
    #[cfg(not(target_os = "macos"))]
    let launcher = destination;
    launcher.with_file_name("perf.txt")
}

pub fn write_report(path: &Path) -> io::Result<()> {
    let directory = path.parent().expect("launcher report directory");
    let system = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    );
    let logical_cores = system.cpus().len();
    let physical_cores = System::physical_core_count().unwrap_or(logical_cores);
    let cpu_score = points(physical_cores as f64, 12.0);
    let cpu = system
        .cpus()
        .first()
        .map(|cpu| cpu.brand())
        .filter(|brand| !brand.is_empty())
        .unwrap_or("Unavailable");

    let memory = system.total_memory() as f64 / GIB;
    let memory_score = points(memory, 32.0);

    let graphics = graphics_adapters();
    let gpu_score = graphics.iter().map(|(_, score)| *score).fold(0.0, f64::max);

    let disks = Disks::new_with_refreshed_list_specifics(
        DiskRefreshKind::nothing().with_kind().with_storage(),
    );
    let volume_path = dunce::canonicalize(directory)?;
    let disk = disks
        .iter()
        .filter(|disk| volume_path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count());
    let (storage, storage_score) = match disk {
        Some(disk) => {
            let capacity = disk.total_space() as f64 / GIB;
            let kind = disk.kind();
            let speed_score = match kind {
                DiskKind::SSD => 7.0,
                DiskKind::HDD => 2.0,
                DiskKind::Unknown(_) => 0.0,
            };
            (
                format!("{kind}, {capacity:.1} GiB"),
                speed_score + points(capacity, 512.0) * 0.3,
            )
        }
        None => ("Unavailable".to_owned(), 0.0),
    };

    let rating = (cpu_score * 0.35 + gpu_score * 0.4 + memory_score * 0.2 + storage_score * 0.05)
        .round() as u8;
    let mut report = tempfile::NamedTempFile::new_in(directory)?;
    writeln!(report, "Rating: {rating}/10")?;
    writeln!(
        report,
        "CPU: {cpu}, {physical_cores} physical cores, {logical_cores} logical cores ({cpu_score:.1}/10)"
    )?;
    if graphics.is_empty() {
        writeln!(report, "GPU: Unavailable ({gpu_score:.1}/10)")?;
    } else {
        for (name, score) in graphics {
            writeln!(report, "GPU: {name} ({score:.1}/10)")?;
        }
    }
    writeln!(report, "RAM: {memory:.1} GiB ({memory_score:.1}/10)")?;
    writeln!(report, "Storage: {storage} ({storage_score:.1}/10)")?;
    report.persist(path)?;
    Ok(())
}

fn points(value: f64, full_score: f64) -> f64 {
    (value / full_score).clamp(0.0, 1.0) * 10.0
}

fn graphics_adapters() -> Vec<(String, f64)> {
    let instance = Instance::new(InstanceDescriptor::new_without_display_handle());
    tauri::async_runtime::block_on(
        instance.enumerate_adapters(Instance::enabled_backend_features()),
    )
    .into_iter()
    .filter_map(|adapter| {
        let info = adapter.get_info();
        let (kind, score) = match info.device_type {
            DeviceType::DiscreteGpu => ("discrete", 10.0),
            DeviceType::IntegratedGpu => ("integrated", 5.0),
            DeviceType::VirtualGpu => ("virtual", 2.0),
            DeviceType::Other => ("unknown type", 2.0),
            DeviceType::Cpu => return None,
        };
        Some((format!("{}, {kind}", info.name), score))
    })
    .collect()
}
