//! Whether anything here draws faster than the processor. Read from files, because asking a graphics driver would load
//! what is to be avoided: a software driver costs about 150 MB and most of a second at the start.

use std::{fs, path::Path};

/// GTK's plain renderer where only the processor draws. Call it first in `main`.
pub fn choose_renderer() {
    const RENDERER: &str = "GSK_RENDERER";
    if std::env::var_os(RENDERER).is_none() && only_processor(Path::new("/")) {
        // SAFETY: the program has no other thread yet.
        #[allow(unsafe_code)]
        unsafe {
            std::env::set_var(RENDERER, "cairo")
        };
    }
}

/// `false` when in doubt: then GTK chooses.
fn only_processor(root: &Path) -> bool {
    // These draw without a render node.
    if ["dev/nvidiactl", "dev/dxg"].iter().any(|device| root.join(device).exists()) {
        return false;
    }
    let Ok(nodes) = fs::read_dir(root.join("sys/class/drm")) else { return false };
    let mut nodes = nodes.flatten().filter(|node| node.file_name().to_string_lossy().starts_with("renderD"));
    nodes.all(|node| is_virtio_without_3d(&node.path().join("device")))
}

/// The graphics card of a virtual machine that shows pictures and no more.
fn is_virtio_without_3d(device: &Path) -> bool {
    let children = fs::read_dir(device).into_iter().flatten().flatten().map(|child| child.path());
    let mut places = children.chain([device.to_owned()]);
    let is_virtio = |place: &Path| {
        let driver = fs::read_link(place.join("driver"));
        driver.is_ok_and(|driver| driver.file_name().is_some_and(|name| name == "virtio_gpu"))
    };
    let Some(card) = places.find(|place| is_virtio(place)) else { return false };
    // One character for each feature. The first is VIRTIO_GPU_F_VIRGL: 3D.
    fs::read_to_string(card.join("features")).is_ok_and(|features| features.starts_with('0'))
}

#[cfg(test)]
mod tests {
    use std::{os::unix::fs::symlink, path::PathBuf};

    use super::*;

    /// A root folder with one graphics card.
    fn machine(name: &str, driver: &str, features: Option<&str>) -> PathBuf {
        let root = std::env::temp_dir().join(format!("segno-graphics-{}-{name}", std::process::id()));
        _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("dev")).unwrap();
        let device = root.join("sys/class/drm/renderD128/device");
        // As on a real one: the virtio device is a child of the PCI device.
        let card = if features.is_some() { device.join("virtio0") } else { device };
        fs::create_dir_all(&card).unwrap();
        symlink(format!("../drivers/{driver}"), card.join("driver")).unwrap();
        _ = features.map(|features| fs::write(card.join("features"), features).unwrap());
        root
    }

    fn judged(root: &Path) -> bool {
        let answer = only_processor(root);
        fs::remove_dir_all(root).unwrap();
        answer
    }

    #[test]
    fn a_virtual_card_without_3d_draws_with_the_processor() {
        assert!(judged(&machine("flat", "virtio_gpu", Some("0100\n"))));
        assert!(!judged(&machine("virgl", "virtio_gpu", Some("1100\n"))));
    }

    #[test]
    fn a_real_card_is_left_to_gtk() {
        for driver in ["i915", "amdgpu", "nouveau"] {
            assert!(!judged(&machine(driver, driver, None)));
        }
    }

    #[test]
    fn without_a_node_only_some_drivers_draw() {
        let root = machine("none", "i915", None);
        fs::remove_dir_all(root.join("sys/class/drm/renderD128")).unwrap();
        assert!(only_processor(&root));
        fs::write(root.join("dev/nvidiactl"), "").unwrap();
        assert!(!only_processor(&root));
        fs::remove_dir_all(&root).unwrap();
        assert!(!only_processor(&root), "nothing is known");
    }
}
