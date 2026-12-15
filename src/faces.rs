//! Visible surface of the closed 3D grid. One RGBA16Uint texel per face.
use crate::sim::Ca3d;
use glam::Vec3;

/// (x, y, z, state << 3 | axis << 1 | positive side), decoded by cubes.wgsl.
pub type Face = [u16; 4];

pub fn collect(ca: &Ca3d, eye: Vec3, faces: &mut Vec<Face>) {
    faces.clear();
    let dims = [ca.nx, ca.ny, ca.nz];
    let strides = [1, ca.nx * ca.nz, ca.nx];
    for (block, group) in ca.cells.chunks(8).enumerate() {
        if group == [0; 8] {
            continue;
        }
        for (offset, &state) in group.iter().enumerate() {
            if state == 0 {
                continue;
            }
            let i = block * 8 + offset;
            let (x, y, z) = (i % ca.nx, i / strides[1], i / ca.nx % ca.nz);
            // At most one face per axis can point towards the camera.
            // Adjacent cells touch, so their shared faces are always hidden.
            for axis in 0..3 {
                let coord = [x, y, z][axis];
                let positive = eye[axis] > coord as f32 + 1.0;
                let exposed = if positive {
                    coord + 1 == dims[axis] || ca.cells[i + strides[axis]] == 0
                } else {
                    eye[axis] < coord as f32 && (coord == 0 || ca.cells[i - strides[axis]] == 0)
                };
                if exposed {
                    let face = (state as u16) << 3 | (axis as u16) << 1 | positive as u16;
                    faces.push([x as u16, y as u16, z as u16, face]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::PRESETS_3D;

    #[test]
    fn camera_selects_only_exposed_faces() {
        let mut ca = Ca3d::with_size(PRESETS_3D[0], 2, 2, 3);
        ca.cells.fill(2);
        let mut faces = Vec::new();
        collect(&ca, Vec3::splat(5.0), &mut faces);
        assert_eq!(faces.len(), 6 + 6 + 4);
        for &[x, y, z, code] in &faces {
            assert_eq!(code >> 3, 2);
            assert_eq!(code & 1, 1);
            let axis = ((code >> 1) & 3) as usize;
            assert_eq!([x, y, z][axis], [1, 1, 2][axis]);
        }
        // Inside the x and y extents of the first cell, looking up +Z.
        collect(&ca, Vec3::new(0.5, 0.5, -1.0), &mut faces);
        assert_eq!(faces.len(), 4);
        assert!(faces.iter().all(|f| f[2] == 0 && f[3] == 20));
        ca.cells.fill(0);
        collect(&ca, Vec3::ZERO, &mut faces);
        assert!(faces.is_empty());
    }
}
