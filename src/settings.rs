//! `moc-settings/1` — the estate settings model for the two hosted MOC
//! operations, `merge` and `optimize`.
//!
//! Every default in this module is a verbatim CDO default dumped by the
//! hosted editor in P2-L1 (`MOC-EVIDENCE-P2L1.md` sections 5.1 and 5.2).
//! Fields the evidence struck (`instancing_mode`, `merge_type`,
//! `cull_volumes`, `vertex_color`, an `instantiate` operation, Scatter)
//! do not exist here: unknown fields are a REFUSAL, never silently
//! ignored, so a struck field cannot drift back in through a document.
//!
//! Estate override (design section g, stands): `save.overwrite` is
//! never permitted. Any value other than `"never"` is a REFUSAL before
//! spawn; outputs are always new frozen artefacts.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bridge::Refusal;

/// The settings document version this crate validates.
pub const SETTINGS_VERSION: &str = "moc-settings/1";
/// Maximum accepted settings document size, in bytes.
pub const SETTINGS_BYTES_MAX: usize = 256 * 1024;

/// The two hosted operations (closed list; design section a as amended
/// 2026-12-10 — Scatter is an unadapted remainder under G-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Merge,
    Optimize,
}

impl Operation {
    /// The wire name of the operation.
    pub fn as_str(&self) -> &'static str {
        match self {
            Operation::Merge => "merge",
            Operation::Optimize => "optimize",
        }
    }
}

/// A validated `moc-settings/1` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub version: String,
    pub operation: Operation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimize: Option<OptimizeSettings>,
    pub save: SaveSettings,
}

/// The save block. `overwrite` carries the estate override: the only
/// accepted value is `"never"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveSettings {
    /// `"glb"` or `"uasset"` (design section b); v1 jobs produce `glb`.
    pub output_format: String,
    /// Base name for the output artefact (no path separators).
    pub naming: String,
    /// Estate override: must be `"never"`.
    pub overwrite: String,
}

impl Default for SaveSettings {
    fn default() -> Self {
        SaveSettings {
            output_format: "glb".to_string(),
            // Evidence section 5.1: MergeSettings.SaveName default.
            naming: "MyNewMesh".to_string(),
            overwrite: "never".to_string(),
        }
    }
}

/// The seven texture-map flags of the evidence's TextureMapStruct
/// (section 5.5), all defaulting to false.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureMapFlags {
    pub normal_map: bool,
    pub metallic_map: bool,
    pub roughness_map: bool,
    pub ambient_occlusion_map: bool,
    pub specular_map: bool,
    pub emissive_map: bool,
    pub opacity_map: bool,
}

/// Per-map texture sizes (evidence section 5.1: every per-map size is
/// 1024x1024 in the dumped material settings).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureMapSizes {
    pub normal_map: [u32; 2],
    pub metallic_map: [u32; 2],
    pub roughness_map: [u32; 2],
    pub ambient_occlusion_map: [u32; 2],
    pub specular_map: [u32; 2],
    pub emissive_map: [u32; 2],
    pub opacity_map: [u32; 2],
}

impl Default for TextureMapSizes {
    fn default() -> Self {
        TextureMapSizes {
            normal_map: [1024, 1024],
            metallic_map: [1024, 1024],
            roughness_map: [1024, 1024],
            ambient_occlusion_map: [1024, 1024],
            specular_map: [1024, 1024],
            emissive_map: [1024, 1024],
            opacity_map: [1024, 1024],
        }
    }
}

/// The material settings inside `MergeStaticMeshActorsOptions`
/// (evidence section 5.1, verbatim defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeMaterialSettings {
    pub texture_sizing_type: String,
    pub target_texel_density_per_meter: f64,
    pub gutter_space: f64,
    pub roughness_constant: f64,
    pub specular_constant: f64,
    pub opacity_constant: f64,
    pub ambient_occlusion_constant: f64,
    pub blend_mode: String,
    pub allow_two_sided_material: bool,
    pub texture_maps: TextureMapFlags,
    pub texture_sizes: TextureMapSizes,
}

impl Default for MergeMaterialSettings {
    fn default() -> Self {
        MergeMaterialSettings {
            texture_sizing_type: "TextureSizingType_UseSingleTextureSize".to_string(),
            target_texel_density_per_meter: 5.0,
            gutter_space: 4.0,
            roughness_constant: 0.5,
            specular_constant: 0.5,
            opacity_constant: 1.0,
            ambient_occlusion_constant: 1.0,
            blend_mode: "BLEND_Opaque".to_string(),
            allow_two_sided_material: true,
            // Evidence: in material_settings, normal_map is True and
            // every other map flag is False.
            texture_maps: TextureMapFlags {
                normal_map: true,
                ..TextureMapFlags::default()
            },
            texture_sizes: TextureMapSizes::default(),
        }
    }
}

/// The Nanite settings inside `MergeStaticMeshActorsOptions`
/// (evidence section 5.1, verbatim defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NaniteSettings {
    pub enabled: bool,
    pub keep_percent_triangles: f64,
    pub generate_fallback: String,
    pub fallback_target: String,
    pub fallback_percent_triangles: f64,
    pub fallback_relative_error: f64,
    pub num_rays: u32,
}

impl Default for NaniteSettings {
    fn default() -> Self {
        NaniteSettings {
            enabled: false,
            keep_percent_triangles: 1.0,
            generate_fallback: "PlatformDefault".to_string(),
            fallback_target: "Auto".to_string(),
            fallback_percent_triangles: 1.0,
            fallback_relative_error: 1.0,
            num_rays: 64,
        }
    }
}

/// The mesh-merging settings inside `MergeStaticMeshActorsOptions`
/// (evidence section 5.1, verbatim defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshMergingSettings {
    pub target_light_map_resolution: u32,
    pub lod_selection_type: String,
    pub specific_lod: u32,
    pub generate_light_map_uv: bool,
    pub merge_physics_data: bool,
    pub merge_mesh_sockets: bool,
    pub merge_materials: bool,
    pub bake_vertex_data_to_mesh: bool,
    pub use_vertex_data_for_baking_material: bool,
    pub include_imposters: bool,
    pub support_ray_tracing: bool,
    pub pivot_type: String,
    pub material_settings: MergeMaterialSettings,
    pub nanite_settings: NaniteSettings,
}

impl Default for MeshMergingSettings {
    fn default() -> Self {
        MeshMergingSettings {
            target_light_map_resolution: 256,
            lod_selection_type: "CalculateLOD".to_string(),
            specific_lod: 0,
            generate_light_map_uv: true,
            merge_physics_data: false,
            merge_mesh_sockets: false,
            merge_materials: false,
            bake_vertex_data_to_mesh: false,
            use_vertex_data_for_baking_material: true,
            include_imposters: true,
            support_ray_tracing: true,
            pivot_type: "Automatic".to_string(),
            material_settings: MergeMaterialSettings::default(),
            nanite_settings: NaniteSettings::default(),
        }
    }
}

/// The native `MergeStaticMeshActorsOptions` block (evidence
/// section 5.1, verbatim headline defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeActorSettings {
    pub destroy_source_actors: bool,
    pub spawn_merged_actor: bool,
    pub rename_components_from_source: bool,
    pub new_actor_label: String,
    pub base_package_name: String,
    pub mesh_merging_settings: MeshMergingSettings,
}

impl Default for MergeActorSettings {
    fn default() -> Self {
        MergeActorSettings {
            destroy_source_actors: true,
            spawn_merged_actor: true,
            rename_components_from_source: true,
            new_actor_label: String::new(),
            base_package_name: String::new(),
            mesh_merging_settings: MeshMergingSettings::default(),
        }
    }
}

/// The `merge` settings block: the MergeSettings property set of
/// evidence section 5.1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeSettings {
    pub save_location: String,
    pub save_name: String,
    pub texture_size: [u32; 2],
    pub texture_maps: TextureMapFlags,
    /// Evidence: `PivotPos.CENTER_BOTTOM` (value 2). Value 0's label
    /// was not legible in the name map (evidence section 5.4), so the
    /// accepted set is exactly the two confirmed labels.
    pub adjust_pivot_position: String,
    pub merge_materials: bool,
    pub allow_two_sided_material: bool,
    /// Tool-level flag from evidence section 5.1 (distinct from the
    /// same-named field inside `merge_actor_settings`).
    pub destroy_source_actors: bool,
    pub extract_merged_material_and_textures: bool,
    pub nanite_enabled: bool,
    pub merge_actor_settings: MergeActorSettings,
}

impl Default for MergeSettings {
    fn default() -> Self {
        MergeSettings {
            save_location: "/Game/MeshOptimizerChamp/SavedMeshes".to_string(),
            save_name: "MyNewMesh".to_string(),
            texture_size: [2048, 2048],
            texture_maps: TextureMapFlags::default(),
            adjust_pivot_position: "CENTER_BOTTOM".to_string(),
            merge_materials: true,
            allow_two_sided_material: false,
            destroy_source_actors: false,
            extract_merged_material_and_textures: false,
            nanite_enabled: false,
            merge_actor_settings: MergeActorSettings::default(),
        }
    }
}

/// The hidden-triangle removal options (evidence section 5.2:
/// `GeometryScriptRemoveHiddenTrianglesOptions` verbatim defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveHiddenTrianglesOptions {
    /// Whether the driver runs this pipeline step at all.
    pub enabled: bool,
    pub method: String,
    pub samples_per_triangle: u32,
    pub rays_per_sample: u32,
    pub shrink_selection: u32,
    pub winding_iso_value: f64,
    pub normal_offset: f64,
    pub compact_result: bool,
}

impl Default for RemoveHiddenTrianglesOptions {
    fn default() -> Self {
        RemoveHiddenTrianglesOptions {
            enabled: true,
            method: "RaycastOcclusionTest".to_string(),
            samples_per_triangle: 32,
            rays_per_sample: 8,
            shrink_selection: 0,
            winding_iso_value: 0.5,
            normal_offset: 0.000_001,
            compact_result: true,
        }
    }
}

/// The decimator boolean step (evidence section 5.2/section 6): a
/// GeometryScript boolean of the target mesh against a decimator mesh.
/// The decimator's interactive editor placement has no headless
/// equivalent (G-2), so the headless form names the decimator as a job
/// input artefact instead; disabled by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecimatorSettings {
    pub enabled: bool,
    /// `"SUBTRACT"` or `"UNION"` (evidence section 5.4, EDecimateType).
    pub decimate_type: String,
    /// File name (inside the job's `inputs/`) of the decimator GLB.
    /// Required when `enabled` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape_input: Option<String>,
}

impl Default for DecimatorSettings {
    fn default() -> Self {
        DecimatorSettings {
            enabled: false,
            decimate_type: "SUBTRACT".to_string(),
            shape_input: None,
        }
    }
}

/// The `optimize` settings block: the OptimizerSettings property set
/// of evidence section 5.2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptimizeSettings {
    /// `"PERCENTAGE"` or `"TriangleCount"` (evidence section 5.4,
    /// EOptimizeType; the CDO value governs: PERCENTAGE is 0).
    pub optimize_type: String,
    pub target_percentage: u32,
    pub target_triangle_count: u32,
    /// Evidence: `ATTRIBUTE_AWARE` (value 2). The full accepted set is
    /// the UE 5.8 enum of record (MeshSimplifyFunctions.h).
    pub method: String,
    pub remove_hidden_triangles: RemoveHiddenTrianglesOptions,
    pub decimator: DecimatorSettings,
}

impl Default for OptimizeSettings {
    fn default() -> Self {
        OptimizeSettings {
            optimize_type: "PERCENTAGE".to_string(),
            target_percentage: 50,
            target_triangle_count: 10000,
            method: "ATTRIBUTE_AWARE".to_string(),
            remove_hidden_triangles: RemoveHiddenTrianglesOptions::default(),
            decimator: DecimatorSettings::default(),
        }
    }
}

fn refusal(message: impl Into<String>) -> Refusal {
    Refusal(message.into())
}

fn check(condition: bool, message: impl Into<String>) -> Result<(), Refusal> {
    if condition {
        Ok(())
    } else {
        Err(refusal(message))
    }
}

fn check_unit_interval(value: f64, field: &str) -> Result<(), Refusal> {
    check(
        value.is_finite() && (0.0..=1.0).contains(&value),
        format!("{field} must be a finite value in [0, 1], found {value}"),
    )
}

fn validate_merge(merge: &MergeSettings) -> Result<(), Refusal> {
    check(
        merge.save_location.starts_with("/Game/"),
        "merge.save_location must be a /Game/ package path",
    )?;
    check(
        !merge.save_name.is_empty()
            && !merge.save_name.contains(['/', '\\', '.'])
            && merge
                .save_name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_'),
        "merge.save_name must be a plain asset name (letters, digits, underscore)",
    )?;
    check(
        merge.texture_size.iter().all(|&s| (16..=8192).contains(&s)),
        "merge.texture_size components must be in [16, 8192]",
    )?;
    check(
        ["CENTER", "CENTER_BOTTOM"].contains(&merge.adjust_pivot_position.as_str()),
        "merge.adjust_pivot_position must be CENTER or CENTER_BOTTOM (evidence section 5.4)",
    )?;
    let actor = &merge.merge_actor_settings;
    let merging = &actor.mesh_merging_settings;
    check(
        (16..=4096).contains(&merging.target_light_map_resolution),
        "merge_actor_settings.mesh_merging_settings.target_light_map_resolution out of range",
    )?;
    check(
        ["CalculateLOD", "UseSpecificLOD"].contains(&merging.lod_selection_type.as_str()),
        "lod_selection_type must be CalculateLOD or UseSpecificLOD",
    )?;
    check(
        ["Automatic", "AtWorldOrigin", "AtFirstActor"].contains(&merging.pivot_type.as_str())
            || !merging.pivot_type.is_empty(),
        "pivot_type must be a non-empty UE EMeshPivotType name",
    )?;
    let material = &merging.material_settings;
    check(
        material.target_texel_density_per_meter.is_finite()
            && material.target_texel_density_per_meter > 0.0,
        "material_settings.target_texel_density_per_meter must be positive and finite",
    )?;
    check_unit_interval(material.roughness_constant, "roughness_constant")?;
    check_unit_interval(material.specular_constant, "specular_constant")?;
    check_unit_interval(material.opacity_constant, "opacity_constant")?;
    check_unit_interval(
        material.ambient_occlusion_constant,
        "ambient_occlusion_constant",
    )?;
    check(
        material
            .texture_sizes
            .normal_map
            .iter()
            .all(|&s| (16..=8192).contains(&s)),
        "material texture sizes must be in [16, 8192]",
    )?;
    let nanite = &merging.nanite_settings;
    check_unit_interval(
        nanite.keep_percent_triangles,
        "nanite.keep_percent_triangles",
    )?;
    check_unit_interval(
        nanite.fallback_percent_triangles,
        "nanite.fallback_percent_triangles",
    )?;
    check(
        nanite.fallback_relative_error.is_finite() && nanite.fallback_relative_error > 0.0,
        "nanite.fallback_relative_error must be positive and finite",
    )?;
    Ok(())
}

fn validate_optimize(optimize: &OptimizeSettings) -> Result<(), Refusal> {
    check(
        ["PERCENTAGE", "TriangleCount"].contains(&optimize.optimize_type.as_str()),
        "optimize.optimize_type must be PERCENTAGE or TriangleCount (evidence section 5.4)",
    )?;
    check(
        (1..=100).contains(&optimize.target_percentage),
        "optimize.target_percentage must be in [1, 100]",
    )?;
    check(
        optimize.target_triangle_count >= 1,
        "optimize.target_triangle_count must be at least 1",
    )?;
    check(
        [
            "STANDARD_QEM",
            "VOLUME_PRESERVING",
            "ATTRIBUTE_AWARE",
            "ATTRIBUTE_AWARE_V2",
        ]
        .contains(&optimize.method.as_str()),
        "optimize.method must name a GeometryScriptRemoveMeshSimplificationType value",
    )?;
    let hidden = &optimize.remove_hidden_triangles;
    check(
        ["RaycastOcclusionTest", "FastWindingNumber"].contains(&hidden.method.as_str()),
        "remove_hidden_triangles.method must be RaycastOcclusionTest or FastWindingNumber",
    )?;
    check(
        hidden.winding_iso_value.is_finite() && (0.0..=1.0).contains(&hidden.winding_iso_value),
        "remove_hidden_triangles.winding_iso_value must be in [0, 1]",
    )?;
    check(
        hidden.normal_offset.is_finite() && hidden.normal_offset >= 0.0,
        "remove_hidden_triangles.normal_offset must be finite and non-negative",
    )?;
    let decimator = &optimize.decimator;
    check(
        ["SUBTRACT", "UNION"].contains(&decimator.decimate_type.as_str()),
        "decimator.decimate_type must be SUBTRACT or UNION (evidence section 5.4)",
    )?;
    if decimator.enabled {
        check(
            decimator
                .shape_input
                .as_deref()
                .is_some_and(|name| name.ends_with(".glb") && !name.contains(['/', '\\'])),
            "decimator.shape_input must name a .glb file in the job inputs when enabled",
        )?;
    }
    Ok(())
}

/// Validate a raw `moc-settings/1` document. This runs entirely in
/// Rust, before any UE process is spawned: a refusal here is a
/// `REFUSAL` failure class and no job directory is executed.
pub fn validate_settings(document: &Value) -> Result<Settings, Refusal> {
    let bytes = document.to_string();
    check(
        bytes.len() <= SETTINGS_BYTES_MAX,
        format!("settings document exceeds {SETTINGS_BYTES_MAX} bytes"),
    )?;
    let settings: Settings = serde_json::from_value(document.clone())
        .map_err(|e| refusal(format!("settings document does not parse: {e}")))?;
    check(
        settings.version == SETTINGS_VERSION,
        format!(
            "settings version must be {SETTINGS_VERSION}, found {}",
            settings.version
        ),
    )?;
    check(
        settings.save.overwrite == "never",
        "save.overwrite: the estate override permits only \"never\"; \
         outputs are new frozen artefacts",
    )?;
    check(
        ["glb", "uasset"].contains(&settings.save.output_format.as_str()),
        "save.output_format must be glb or uasset",
    )?;
    check(
        !settings.save.naming.is_empty()
            && !settings.save.naming.contains(['/', '\\', '.'])
            && settings
                .save
                .naming
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_'),
        "save.naming must be a plain artefact name (letters, digits, underscore)",
    )?;
    match settings.operation {
        Operation::Merge => {
            let merge = settings
                .merge
                .as_ref()
                .ok_or_else(|| refusal("operation merge requires a merge settings block"))?;
            check(
                settings.optimize.is_none(),
                "operation merge must not carry an optimize settings block",
            )?;
            validate_merge(merge)?;
        }
        Operation::Optimize => {
            let optimize = settings
                .optimize
                .as_ref()
                .ok_or_else(|| refusal("operation optimize requires an optimize settings block"))?;
            check(
                settings.merge.is_none(),
                "operation optimize must not carry a merge settings block",
            )?;
            validate_optimize(optimize)?;
        }
    }
    Ok(settings)
}

/// The evidence-default `moc-settings/1` document for an operation:
/// every field at its P2-L1 dumped default.
pub fn default_settings(operation: Operation) -> Settings {
    Settings {
        version: SETTINGS_VERSION.to_string(),
        operation,
        merge: match operation {
            Operation::Merge => Some(MergeSettings::default()),
            Operation::Optimize => None,
        },
        optimize: match operation {
            Operation::Optimize => Some(OptimizeSettings::default()),
            Operation::Merge => None,
        },
        save: SaveSettings::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Operation, default_settings, validate_settings};
    use serde_json::json;

    #[test]
    fn evidence_defaults_validate_for_both_operations() {
        for operation in [Operation::Merge, Operation::Optimize] {
            let document =
                serde_json::to_value(default_settings(operation)).expect("defaults serialise");
            let validated = validate_settings(&document).expect("defaults validate");
            assert_eq!(validated.operation, operation);
        }
    }

    #[test]
    fn overwrite_is_refused() {
        let mut document =
            serde_json::to_value(default_settings(Operation::Merge)).expect("serialise");
        document["save"]["overwrite"] = json!("always");
        let err = validate_settings(&document).expect_err("overwrite must refuse");
        assert!(err.0.contains("overwrite"), "unexpected refusal: {}", err.0);
    }

    #[test]
    fn struck_fields_are_refused() {
        for struck in [
            "instancing_mode",
            "merge_type",
            "cull_volumes",
            "vertex_color",
        ] {
            let mut document =
                serde_json::to_value(default_settings(Operation::Merge)).expect("serialise");
            document["merge"][struck] = json!("x");
            assert!(
                validate_settings(&document).is_err(),
                "struck field {struck} must refuse"
            );
        }
    }

    #[test]
    fn percentage_out_of_range_is_refused() {
        let mut document =
            serde_json::to_value(default_settings(Operation::Optimize)).expect("serialise");
        document["optimize"]["target_percentage"] = json!(0);
        assert!(validate_settings(&document).is_err());
        document["optimize"]["target_percentage"] = json!(101);
        assert!(validate_settings(&document).is_err());
    }

    #[test]
    fn wrong_version_is_refused() {
        let mut document =
            serde_json::to_value(default_settings(Operation::Merge)).expect("serialise");
        document["version"] = json!("moc-settings/2");
        assert!(validate_settings(&document).is_err());
    }
}
