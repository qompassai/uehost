# uehost-core driver template (moc-settings/1, operations merge + optimize).
#
# This file is an artefact of the uehost-core crate: the bridge emits
# it into every job directory verbatim and the hosted editor runs it
# with -ExecutePythonScript. It is never hand-maintained per engine.
#
# The kernels are UE's own editor libraries (core-waiver): Interchange
# GLB import, MergeStaticMeshActors, GeometryScript simplify /
# hidden-triangle removal / boolean, and GLB export via the
# Interchange/GLTFExporter route. If a named UE Python API route is
# unavailable in this build, the driver reports that operation as
# NOT REACHED with the verbatim failure; it never substitutes a
# different-semantics route silently (fallbacks below are the same
# named library function on its older subsystem home, and the route
# actually used is recorded in driver-result.json).

import json
import os
import sys
import traceback

JOB_DIR = os.environ.get("UEHOST_JOB_DIR") or os.path.dirname(os.path.abspath(__file__))
RESULT_PATH = os.path.join(JOB_DIR, "driver-result.json")
DEST = "/Game/Job/Inputs"
OUT_DEST = "/Game/Job/Output"


def write_result(payload):
    with open(RESULT_PATH, "w", encoding="utf-8") as handle:
        json.dump(payload, handle, indent=2, sort_keys=True)


def set_prop(obj, name, value, applied, unapplied):
    """Set one editor property, recording the outcome by name."""
    try:
        obj.set_editor_property(name, value)
        applied.append(name)
        return True
    except Exception as exc:  # property absent in this build
        unapplied.append("%s: %s" % (name, exc))
        return False


def enum_value(enum_cls, *candidate_names):
    """Resolve an enum member by trying the generated Python names."""
    last = None
    for name in candidate_names:
        try:
            return getattr(enum_cls, name)
        except Exception as exc:
            last = exc
    raise RuntimeError("no enum member %s on %s: %s" % (candidate_names, enum_cls, last))


def import_glb(unreal, path, dest):
    asset_tools = unreal.AssetToolsHelpers.get_asset_tools()
    task = unreal.AssetImportTask()
    task.set_editor_property("filename", path)
    task.set_editor_property("destination_path", dest)
    task.set_editor_property("save", True)
    try:
        task.set_editor_property("replace_existing", False)
    except Exception:
        pass
    asset_tools.import_asset_tasks([task])
    imported = list(task.get_editor_property("imported_object_paths"))
    if not imported:
        raise RuntimeError("Interchange import of %s produced no assets" % path)
    for object_path in imported:
        asset = unreal.load_asset(object_path)
        if isinstance(asset, unreal.StaticMesh):
            return asset, imported
    raise RuntimeError(
        "Interchange import of %s produced no StaticMesh: %r" % (path, imported)
    )


def export_glb(unreal, mesh, out_path, notes):
    errors = []
    try:
        task = unreal.AssetExportTask()
        task.set_editor_property("object", mesh)
        task.set_editor_property("exporter", unreal.GLTFExporter())
        task.set_editor_property("filename", out_path)
        task.set_editor_property("automated", True)
        task.set_editor_property("prompt", False)
        try:
            task.set_editor_property("options", unreal.GLTFExportOptions())
        except Exception as exc:
            notes.append("GLTFExportOptions unavailable: %s" % exc)
        unreal.Exporter.run_asset_export_task(task)
        if os.path.exists(out_path) and os.path.getsize(out_path) > 0:
            notes.append("export route: AssetExportTask + GLTFExporter")
            return
        errors.append("AssetExportTask export produced no file at %s" % out_path)
    except Exception as exc:
        errors.append("AssetExportTask export failed: %s" % exc)
    try:
        options = unreal.GLTFExportOptions()
        unreal.GLTFExporter.export_to_gltf(mesh, out_path, options, set())
        if os.path.exists(out_path) and os.path.getsize(out_path) > 0:
            notes.append("export route: GLTFExporter.export_to_gltf")
            return
    except Exception as exc:
        errors.append("GLTFExporter.export_to_gltf failed: %s" % exc)
    raise RuntimeError("GLB export failed: " + " | ".join(errors))


def spawn_static_mesh_actor(unreal, mesh, index):
    subsystem = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    location = unreal.Vector(float(index) * 300.0, 0.0, 0.0)
    actor = subsystem.spawn_actor_from_class(unreal.StaticMeshActor, location)
    if actor is None:
        raise RuntimeError("spawn_actor_from_class returned None")
    component = actor.get_editor_property("static_mesh_component")
    component.set_editor_property("static_mesh", mesh)
    return actor


def run_merge(unreal, request, notes):
    settings = request["settings"]["merge"]
    actor_settings = settings["merge_actor_settings"]
    merging = actor_settings["mesh_merging_settings"]
    inputs = request["inputs"]
    if len(inputs) < 2:
        raise RuntimeError("merge requires at least two inputs")
    actors = []
    for index, ref in enumerate(inputs):
        mesh, _imported = import_glb(
            unreal, os.path.join(JOB_DIR, "inputs", ref["name"]), DEST
        )
        actors.append(spawn_static_mesh_actor(unreal, mesh, index))
    applied, unapplied = [], []
    options = unreal.MergeStaticMeshActorsOptions()
    package_name = OUT_DEST + "/" + settings["save_name"]
    set_prop(options, "base_package_name", package_name, applied, unapplied)
    set_prop(
        options,
        "destroy_source_actors",
        bool(actor_settings["destroy_source_actors"]),
        applied,
        unapplied,
    )
    set_prop(
        options,
        "spawn_merged_actor",
        bool(actor_settings["spawn_merged_actor"]),
        applied,
        unapplied,
    )
    set_prop(
        options,
        "rename_components_from_source",
        bool(actor_settings["rename_components_from_source"]),
        applied,
        unapplied,
    )
    set_prop(
        options, "new_actor_label", str(actor_settings["new_actor_label"]), applied, unapplied
    )
    try:
        nested = options.get_editor_property("mesh_merging_settings")
        set_prop(
            nested,
            "target_light_map_resolution",
            int(merging["target_light_map_resolution"]),
            applied,
            unapplied,
        )
        set_prop(
            nested,
            "generate_light_map_uv",
            bool(merging["generate_light_map_uv"]),
            applied,
            unapplied,
        )
        set_prop(
            nested,
            "merge_materials",
            bool(merging["merge_materials"]),
            applied,
            unapplied,
        )
        options.set_editor_property("mesh_merging_settings", nested)
        applied.append("mesh_merging_settings")
    except Exception as exc:
        unapplied.append("mesh_merging_settings: %s" % exc)
    notes["merge_applied"] = applied
    notes["merge_unapplied"] = unapplied

    merged_actor = None
    route_errors = []
    try:
        subsystem = unreal.get_editor_subsystem(unreal.StaticMeshEditorSubsystem)
        outcome = subsystem.merge_static_mesh_actors(actors, options)
        notes["merge_route"] = "StaticMeshEditorSubsystem.merge_static_mesh_actors"
        if isinstance(outcome, (tuple, list)):
            for item in outcome:
                if isinstance(item, unreal.StaticMeshActor):
                    merged_actor = item
            if outcome and isinstance(outcome[0], bool) and not outcome[0]:
                raise RuntimeError("merge_static_mesh_actors returned False")
        elif isinstance(outcome, unreal.StaticMeshActor):
            merged_actor = outcome
    except Exception as exc:
        route_errors.append("StaticMeshEditorSubsystem route: %s" % exc)
    if merged_actor is None:
        try:
            outcome = unreal.EditorLevelLibrary.merge_static_mesh_actors(actors, options)
            notes["merge_route"] = "EditorLevelLibrary.merge_static_mesh_actors"
            if isinstance(outcome, (tuple, list)):
                for item in outcome:
                    if isinstance(item, unreal.StaticMeshActor):
                        merged_actor = item
                if outcome and isinstance(outcome[0], bool) and not outcome[0]:
                    raise RuntimeError("merge_static_mesh_actors returned False")
            elif isinstance(outcome, unreal.StaticMeshActor):
                merged_actor = outcome
        except Exception as exc:
            route_errors.append("EditorLevelLibrary route: %s" % exc)
    merged_mesh = None
    if merged_actor is not None:
        component = merged_actor.get_editor_property("static_mesh_component")
        merged_mesh = component.get_editor_property("static_mesh")
    if merged_mesh is None:
        merged_mesh = unreal.load_asset(package_name)
    if merged_mesh is None:
        raise RuntimeError(
            "NOT REACHED: MergeStaticMeshActors produced no merged mesh: "
            + " | ".join(route_errors),
            )
    out_name = request["settings"]["save"]["naming"] + ".glb"
    out_path = os.path.join(JOB_DIR, "outputs", out_name)
    export_glb(unreal, merged_mesh, out_path, notes.setdefault("export", []))
    return [out_name]


def dynamic_mesh_from_static(unreal, static_mesh):
    # UE 5.8 surface (probed in the installed build, 2026-12-10): the
    # UE5.3-era GeometryScriptLibrary_MeshAssetFunctions class does not
    # exist in 5.8; the copy functions live on GeometryScript_AssetUtils
    # and take GeometryScriptCopyMeshFromAssetOptions /
    # GeometryScriptMeshReadLOD.
    dm = unreal.DynamicMesh()
    debug = unreal.GeometryScriptDebug()
    errors = []
    forms = [
        ("copy_mesh_from_static_mesh_v2(6-arg)", lambda lib: lib.copy_mesh_from_static_mesh_v2(
            static_mesh, dm, unreal.GeometryScriptCopyMeshFromAssetOptions(),
            unreal.GeometryScriptMeshReadLOD(), True, debug)),
        ("copy_mesh_from_static_mesh_v2(4-arg)", lambda lib: lib.copy_mesh_from_static_mesh_v2(
            static_mesh, dm, unreal.GeometryScriptCopyMeshFromAssetOptions(),
            unreal.GeometryScriptMeshReadLOD())),
        ("copy_mesh_from_static_mesh(4-arg)", lambda lib: lib.copy_mesh_from_static_mesh(
            static_mesh, dm, unreal.GeometryScriptCopyMeshFromAssetOptions(),
            unreal.GeometryScriptMeshReadLOD())),
    ]
    for label, form in forms:
        try:
            lib = unreal.GeometryScript_AssetUtils
            form(lib)
            return dm, label
        except Exception as exc:
            errors.append("%s: %s" % (label, exc))
    raise RuntimeError(
        "NOT REACHED: CopyMeshFromStaticMesh route unavailable: " + " | ".join(errors)
    )


def triangle_count(unreal, dm):
    for attr in ("get_triangle_count", "triangle_count"):
        fn = getattr(dm, attr, None)
        if callable(fn):
            try:
                return int(fn())
            except Exception:
                pass
    try:
        lib = unreal.GeometryScriptLibrary_MeshQueryFunctions
        return int(lib.get_num_triangles(dm))
    except Exception as exc:
        raise RuntimeError("cannot read the dynamic mesh triangle count: %s" % exc)


def run_optimize(unreal, request, notes):
    settings = request["settings"]["optimize"]
    inputs = request["inputs"]
    decimator_name = None
    if settings["decimator"]["enabled"]:
        decimator_name = settings["decimator"]["shape_input"]
    primary = [ref for ref in inputs if ref["name"] != decimator_name]
    if len(primary) != 1:
        raise RuntimeError("optimize requires exactly one primary input")
    static_mesh, _imported = import_glb(
        unreal, os.path.join(JOB_DIR, "inputs", primary[0]["name"]), DEST
    )
    dm, copy_route = dynamic_mesh_from_static(unreal, static_mesh)
    notes["copy_route"] = copy_route
    before = triangle_count(unreal, dm)
    notes["triangles_before"] = before
    if settings["optimize_type"] == "PERCENTAGE":
        target = max(1, int(round(before * float(settings["target_percentage"]) / 100.0)))
    else:
        target = int(settings["target_triangle_count"])
    notes["triangles_target"] = target
    applied, unapplied = [], []
    options = unreal.GeometryScriptSimplifyMeshOptions()
    method = enum_value(
        unreal.GeometryScriptRemoveMeshSimplificationType,
        settings["method"],
        {
            "STANDARD_QEM": "StandardQEM",
            "VOLUME_PRESERVING": "VolumePreserving",
            "ATTRIBUTE_AWARE": "AttributeAware",
            "ATTRIBUTE_AWARE_V2": "AttributeAwareV2",
        }.get(settings["method"], settings["method"]),
    )
    set_prop(options, "method", method, applied, unapplied)
    dm.apply_simplify_to_triangle_count(target, options)
    notes["simplify_applied"] = applied
    notes["simplify_unapplied"] = unapplied
    hidden = settings["remove_hidden_triangles"]
    if hidden["enabled"]:
        h_options = unreal.GeometryScriptRemoveHiddenTrianglesOptions()
        h_applied, h_unapplied = [], []
        h_method = enum_value(
            unreal.GeometryScriptRemoveHiddenTrianglesMethod,
            hidden["method"],
            {"RaycastOcclusionTest": "RAYCAST_OCCLUSION_TEST"}.get(
                hidden["method"], hidden["method"]
            ),
        )
        set_prop(h_options, "method", h_method, h_applied, h_unapplied)
        set_prop(
            h_options,
            "samples_per_triangle",
            int(hidden["samples_per_triangle"]),
            h_applied,
            h_unapplied,
        )
        set_prop(
            h_options, "rays_per_sample", int(hidden["rays_per_sample"]), h_applied, h_unapplied
        )
        set_prop(
            h_options,
            "shrink_selection",
            int(hidden["shrink_selection"]),
            h_applied,
            h_unapplied,
        )
        set_prop(
            h_options,
            "winding_iso_value",
            float(hidden["winding_iso_value"]),
            h_applied,
            h_unapplied,
        )
        set_prop(
            h_options, "normal_offset", float(hidden["normal_offset"]), h_applied, h_unapplied
        )
        set_prop(
            h_options, "compact_result", bool(hidden["compact_result"]), h_applied, h_unapplied
        )
        dm.remove_hidden_triangles(h_options)
        notes["hidden_applied"] = h_applied
        notes["hidden_unapplied"] = h_unapplied
    if settings["decimator"]["enabled"]:
        tool_mesh_asset, _imp = import_glb(
            unreal, os.path.join(JOB_DIR, "inputs", decimator_name), DEST
        )
        tool_dm, _route = dynamic_mesh_from_static(unreal, tool_mesh_asset)
        operation = enum_value(
            unreal.GeometryScriptBooleanOperation,
            settings["decimator"]["decimate_type"],
            {"SUBTRACT": "Subtract", "UNION": "Union"}.get(
                settings["decimator"]["decimate_type"], settings["decimator"]["decimate_type"]
            ),
        )
        dm.apply_mesh_boolean(
            unreal.Transform(),
            tool_dm,
            unreal.Transform(),
            operation,
            unreal.GeometryScriptMeshBooleanOptions(),
        )
        notes["decimator_applied"] = settings["decimator"]["decimate_type"]
    notes["triangles_after"] = triangle_count(unreal, dm)

    out_package = OUT_DEST + "/" + request["settings"]["save"]["naming"]
    source_path = static_mesh.get_path_name().split(".")[0]
    duplicated = unreal.EditorAssetLibrary.duplicate_asset(source_path, out_package)
    if duplicated is None:
        raise RuntimeError("duplicate_asset to %s failed" % out_package)
    new_mesh = unreal.load_asset(out_package)
    lib = unreal.GeometryScript_AssetUtils
    errors = []
    copied = False
    for label, form in [
        ("copy_mesh_to_static_mesh(4-arg)", lambda: lib.copy_mesh_to_static_mesh(
            dm, new_mesh, unreal.GeometryScriptCopyMeshToAssetOptions(),
            unreal.GeometryScriptMeshWriteLOD())),
        ("copy_mesh_to_static_mesh(6-arg)", lambda: lib.copy_mesh_to_static_mesh(
            dm, new_mesh, unreal.GeometryScriptCopyMeshToAssetOptions(),
            unreal.GeometryScriptMeshWriteLOD(), True, unreal.GeometryScriptDebug())),
    ]:
        try:
            form()
            copied = True
            notes["copy_back_route"] = label
            break
        except Exception as exc:
            errors.append("%s: %s" % (label, exc))
    if not copied:
        raise RuntimeError(
            "NOT REACHED: CopyMeshToStaticMesh route unavailable: " + " | ".join(errors)
        )
    unreal.EditorAssetLibrary.save_asset(out_package, only_if_is_dirty=False)
    out_name = request["settings"]["save"]["naming"] + ".glb"
    out_path = os.path.join(JOB_DIR, "outputs", out_name)
    export_glb(unreal, new_mesh, out_path, notes.setdefault("export", []))
    return [out_name]


def main():
    notes = {}
    try:
        import unreal

        with open(os.path.join(JOB_DIR, "request.json"), encoding="utf-8") as handle:
            request = json.load(handle)
        os.makedirs(os.path.join(JOB_DIR, "outputs"), exist_ok=True)
        operation = request["operation"]
        if operation == "merge":
            outputs = run_merge(unreal, request, notes)
        elif operation == "optimize":
            outputs = run_optimize(unreal, request, notes)
        else:
            raise RuntimeError("unknown operation %r" % operation)
        write_result({"status": "ok", "operation": operation, "outputs": outputs,
                      "notes": notes})
    except Exception as exc:
        text = "".join(traceback.format_exception(type(exc), exc, exc.__traceback__))
        write_result({
            "status": "error",
            "error": "%s: %s" % (type(exc).__name__, exc),
            "not_reached": "NOT REACHED" in str(exc),
            "traceback_tail": text[-4000:],
            "notes": notes,
        })
        sys.stderr.write(text)


main()
