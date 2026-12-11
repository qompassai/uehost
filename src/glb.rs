//! Minimal GLB inspection owned by the host: sha256 of a file and the
//! triangle count read from the GLB's own JSON chunk (accessor counts),
//! checked before any downstream parse (the GeoFunc G4 shape).

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::bridge::Refusal;

/// The GLB binary magic (`glTF`).
const GLB_MAGIC: u32 = 0x4654_6C67;
/// The GLB JSON chunk type (`JSON`).
const GLB_CHUNK_JSON: u32 = 0x4E4F_534A;
/// Maximum GLB header/JSON inspected by the host, in bytes.
pub const GLB_JSON_BYTES_MAX: usize = 64 * 1024 * 1024;

/// The sha256 of a file's bytes, as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String, Refusal> {
    let bytes =
        fs::read(path).map_err(|e| Refusal(format!("cannot read {}: {e}", path.display())))?;
    Ok(sha256_bytes(&bytes))
}

/// The sha256 of an in-memory byte string, as lowercase hex.
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Count triangles in a GLB from its accessor counts: for each mesh
/// primitive, the index accessor count / 3 when indexed, else the
/// POSITION accessor count / 3. Returns a refusal for a malformed GLB.
pub fn glb_triangle_count(path: &Path) -> Result<u64, Refusal> {
    let bytes =
        fs::read(path).map_err(|e| Refusal(format!("cannot read {}: {e}", path.display())))?;
    if bytes.len() < 20 || read_u32(&bytes, 0) != Some(GLB_MAGIC) {
        return Err(Refusal(format!("{} is not a GLB file", path.display())));
    }
    let json_len = read_u32(&bytes, 12)
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| Refusal("GLB JSON chunk length is unrepresentable".to_string()))?;
    if read_u32(&bytes, 16) != Some(GLB_CHUNK_JSON) || json_len > GLB_JSON_BYTES_MAX {
        return Err(Refusal(format!(
            "{}: first GLB chunk is not a bounded JSON chunk",
            path.display()
        )));
    }
    let json_end = 20usize
        .checked_add(json_len)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| Refusal("GLB JSON chunk overruns the file".to_string()))?;
    let document: serde_json::Value = serde_json::from_slice(&bytes[20..json_end])
        .map_err(|e| Refusal(format!("GLB JSON chunk does not parse: {e}")))?;
    let accessors = document
        .get("accessors")
        .and_then(|v| v.as_array())
        .ok_or_else(|| Refusal("GLB carries no accessors array".to_string()))?;
    let accessor_count = |index: u64| -> Option<u64> {
        accessors
            .get(usize::try_from(index).ok()?)?
            .get("count")?
            .as_u64()
    };
    let mut triangles: u64 = 0;
    let meshes = document
        .get("meshes")
        .and_then(|v| v.as_array())
        .ok_or_else(|| Refusal("GLB carries no meshes array".to_string()))?;
    for mesh in meshes {
        let primitives = mesh
            .get("primitives")
            .and_then(|v| v.as_array())
            .ok_or_else(|| Refusal("GLB mesh carries no primitives array".to_string()))?;
        for primitive in primitives {
            // Only triangle primitives (mode 4, the default) count.
            if primitive.get("mode").and_then(|v| v.as_u64()).unwrap_or(4) != 4 {
                continue;
            }
            let count = match primitive.get("indices").and_then(|v| v.as_u64()) {
                Some(index) => accessor_count(index),
                None => primitive
                    .get("attributes")
                    .and_then(|a| a.get("POSITION"))
                    .and_then(|v| v.as_u64())
                    .and_then(accessor_count),
            }
            .ok_or_else(|| Refusal("GLB primitive references a missing accessor".to_string()))?;
            triangles = triangles
                .checked_add(count / 3)
                .ok_or_else(|| Refusal("GLB triangle count overflowed".to_string()))?;
        }
    }
    Ok(triangles)
}

#[cfg(test)]
mod tests {
    use super::sha256_bytes;

    #[test]
    fn sha256_of_empty_is_the_known_digest() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
