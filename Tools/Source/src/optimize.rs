// process_single_kmz — port dari optimize_process_kmz.py baris 7698-7886.
// Membaca KMZ, menjalankan pass optimizer pada doc.kml, menulis KMZ baru.
// Non-kml entry disalin apa adanya, persis seperti Python (zf_out.writestr
// item mentah).

use crate::helpers as H;
use crate::kml::{parse, parser::ParseResult, to_string};
use crate::kmz::{read_all, write_all, KmzEntry};
use crate::passes;
use regex::Regex;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct OptStats {
    pub deleted: usize,
    pub boundaries: usize,
    pub review_kept: bool,
    pub hanging_deleted: bool,
    pub housecounts: usize,
    pub dup_points: usize,
    pub dup_lines: usize,
    pub slack_removed: usize,
    pub slack_snapped: usize,
    pub jc_moved: usize,
    pub hp_named: usize,
    pub coil_renamed: usize,
    pub cables_moved: usize,
    pub styles_dropped: usize,
    pub fat_anchors_rerouted: usize,
}

fn compute_cleaned_base_name_from_tree(
    input_kmz: &str,
    content_codes: &[String],
    no_skip: bool,
    fdt_re: &Regex,
) -> Option<String> {
    let original_filename = Path::new(input_kmz)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fdt_codes: BTreeSet<String> = fdt_re
        .find_iter(&original_filename)
        .map(|m| m.as_str().to_string())
        .collect();
    let is_multi = fdt_codes.len() > 1 || content_codes.len() > 1;
    if is_multi && !no_skip {
        return None;
    }
    let stem = Path::new(&original_filename)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut cleaned_base_name = match stem.find("_LEVELS_MYREP") {
        Some(idx) => stem[..idx].to_string(),
        None => stem,
    };
    if is_multi && no_skip {
        let mut union: BTreeSet<String> = content_codes.iter().cloned().collect();
        union.extend(fdt_codes);
        let reconstructed = union.into_iter().collect::<Vec<_>>().join(" & ");
        if !reconstructed.is_empty() {
            cleaned_base_name = reconstructed;
        }
    }
    Some(cleaned_base_name)
}

enum OutputTarget<'a> {
    Exact(&'a str),
    Dir(&'a Path),
    AutoDefault,
}

pub fn process_single_kmz(
    input_kmz: &str,
    output_kmz: &str,
    segment_name: &str,
    keep_duplicates: bool,
    fdt_re: &Regex,
) -> Result<OptStats, String> {
    process_single_kmz_inner(
        input_kmz,
        OutputTarget::Exact(output_kmz),
        Some(segment_name),
        false,
        keep_duplicates,
        fdt_re,
    )
    .map(|opt| opt.expect("explicit output always runs").2)
}

pub fn process_single_kmz_auto(
    input_kmz: &str,
    output_kmz: Option<&str>,
    no_skip: bool,
    keep_duplicates: bool,
    fdt_re: &Regex,
) -> Result<Option<(String, OptStats)>, String> {
    let target = match output_kmz {
        Some(p) => OutputTarget::Exact(p),
        None => OutputTarget::AutoDefault,
    };
    process_single_kmz_inner(input_kmz, target, None, no_skip, keep_duplicates, fdt_re)
        .map(|opt| opt.map(|(_, seg, st)| (seg, st)))
}

pub fn process_single_kmz_auto_into_dir(
    input_kmz: &str,
    out_dir: &Path,
    no_skip: bool,
    keep_duplicates: bool,
    fdt_re: &Regex,
) -> Result<Option<(PathBuf, String, OptStats)>, String> {
    process_single_kmz_inner(
        input_kmz,
        OutputTarget::Dir(out_dir),
        None,
        no_skip,
        keep_duplicates,
        fdt_re,
    )
}

fn process_single_kmz_inner(
    input_kmz: &str,
    target: OutputTarget<'_>,
    explicit_segment_name: Option<&str>,
    no_skip: bool,
    keep_duplicates: bool,
    fdt_re: &Regex,
) -> Result<Option<(PathBuf, String, OptStats)>, String> {
    let entries = read_all(input_kmz).map_err(|e| e.to_string())?;
    let mut out: Vec<KmzEntry> = Vec::with_capacity(entries.len());
    let mut st = OptStats {
        deleted: 0,
        boundaries: 0,
        review_kept: false,
        hanging_deleted: false,
        housecounts: 0,
        dup_points: 0,
        dup_lines: 0,
        slack_removed: 0,
        slack_snapped: 0,
        jc_moved: 0,
        hp_named: 0,
        coil_renamed: 0,
        cables_moved: 0,
        styles_dropped: 0,
        fat_anchors_rerouted: 0,
    };
    let mut first_parsed: Option<(usize, ParseResult)> = None;
    let mut resolved_segment_name = explicit_segment_name.map(|s| s.to_string());
    if resolved_segment_name.is_none() {
        let mut content_codes: Vec<String> = Vec::new();
        for (idx, e) in entries.iter().enumerate() {
            if e.is_kml {
                let raw = std::str::from_utf8(&e.data).map_err(|err| err.to_string())?;
                let sanitized = H::sanitize_kml(raw);
                let pr = parse(&sanitized)?;
                content_codes = passes::structure::detect_content_segments(&pr.tree, &pr.ns);
                first_parsed = Some((idx, pr));
                break;
            }
        }
        match compute_cleaned_base_name_from_tree(input_kmz, &content_codes, no_skip, fdt_re) {
            Some(name) => resolved_segment_name = Some(name),
            None => return Ok(None),
        }
    }
    let segment_name_owned = resolved_segment_name.unwrap_or_default();
    let segment_name = segment_name_owned.as_str();
    let output_path: PathBuf = match target {
        OutputTarget::Exact(p) => PathBuf::from(p),
        OutputTarget::Dir(d) => d.join(format!("{segment_name}.kmz")),
        OutputTarget::AutoDefault => PathBuf::from(format!("Output/{segment_name}/{segment_name}.kmz")),
    };
    let output_kmz = output_path.to_string_lossy().into_owned();
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    for (idx, e) in entries.iter().enumerate() {
        if !e.is_kml {
            out.push(KmzEntry {
                name: e.name.clone(),
                is_kml: false,
                modified: e.modified,
                method: e.method,
                unix_mode: e.unix_mode,
                ext_attr: e.ext_attr,
                data: e.data.clone(),
            });
            continue;
        }
        let pr = if first_parsed.as_ref().is_some_and(|(fi, _)| *fi == idx) {
            first_parsed.take().expect("checked is_some").1
        } else {
            let raw = std::str::from_utf8(&e.data).map_err(|err| err.to_string())?;
            let raw = H::sanitize_kml(raw);
            parse(&raw)?
        };
        let mut tree = pr.tree;
        let ns = pr.ns;
        let root_id = tree.root;
        let naming_source_paths =
            passes::finish::default_geometry_source_paths(&mut tree, &ns, true);
        let doc = tree
            .find_first_from(root_id, &H::q(&ns, "Document"))
            .unwrap_or(root_id);

        let fname = std::path::Path::new(input_kmz)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let fdt_matches: Vec<String> = fdt_re
            .find_iter(&fname)
            .map(|m| m.as_str().to_string())
            .collect();
        let base_segments: Vec<String> = if !fdt_matches.is_empty() {
            fdt_matches.clone()
        } else if !segment_name.is_empty() {
            vec![segment_name.to_string()]
        } else {
            Vec::new()
        };
        let seg_refs: Vec<&str> = base_segments.iter().map(|s| s.as_str()).collect();
        let segment_names = H::build_segment_universe(&tree, &ns, &seg_refs);
        let mut proj_name = if !segment_name.is_empty() {
            segment_name.to_string()
        } else if let Some(b) = base_segments.first() {
            b.clone()
        } else {
            String::new()
        };
        if !proj_name.is_empty() && !fdt_re.is_match(&proj_name) {
            let pname0 = tree.child(doc, &format!("{{{ns}}}name"));
            let orig = pname0.and_then(|p| tree.text(p)).unwrap_or("");
            proj_name = fdt_re
                .find(orig)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
        }
        if !proj_name.is_empty() {
            if let Some(pname) = tree.child(doc, &format!("{{{ns}}}name")) {
                tree.set_text(pname, Some(proj_name.clone()));
            }
            for child in tree.children(doc) {
                if tree.tag(child) != &format!("{{{ns}}}Folder") {
                    continue;
                }
                if let Some(cname) = tree.child(child, &format!("{{{ns}}}name")) {
                    let t = tree.text(cname).unwrap_or("").trim().to_string();
                    if t != proj_name && is_legacy_name(&t) {
                        tree.set_text(cname, Some(proj_name.clone()));
                    }
                }
            }
        }

        passes::structure::normalize_name_dashes(&mut tree, &ns);
        passes::structure::create_cluster_line_group(&mut tree, &ns);
        passes::structure::unflatten_asal_folders(&mut tree, &ns, doc, &segment_names);
        st.cables_moved += passes::structure::route_single_line_cables(&mut tree, &ns);
        passes::structure::rename_raw_distribution_cables(&mut tree, &ns, &segment_names);
        st.hp_named += passes::structure::name_unnamed_hp_cover(&mut tree, &ns);
        st.coil_renamed += passes::structure::rename_coilan_to_slack(&mut tree, &ns);
        let is_fttx = fdt_matches.is_empty()
            && !passes::structure::fttb_has_structural_folder(&tree, &ns);
        if is_fttx {
            passes::structure::structure_fttb_files(&mut tree, &ns);
        }
        let root_id = tree.root;
        let style_index = passes::classify::StyleIdIndex::build(&tree, root_id);
        let mut path_folders: Vec<String> = Vec::new();
        passes::classify::process_tree(
            &mut tree,
            &ns,
            root_id,
            &mut path_folders,
            doc,
            root_id,
            &segment_names,
            &style_index,
        );
        st.housecounts += passes::relocate_a::relocate_housecounts(&mut tree, &ns);
        st.housecounts += passes::relocate_a::route_proven_homepass(&mut tree, &ns);
        passes::relocate_a::relocate_fdt_hp_counters(&mut tree, &ns);
        let (d_count, h_deleted) = passes::relocate_a::clean_review_unclassified(&mut tree, &ns);
        st.deleted += d_count;
        if h_deleted {
            st.hanging_deleted = true;
        }
        st.styles_dropped += passes::normalize::drop_unreferenced_id_styles(&mut tree, &ns);
        if is_fttx {
            passes::structure::rename_fttx_folders(&mut tree, &ns);
            passes::structure::dissolve_generic_pole_folders(&mut tree, &ns);
            passes::structure::clean_empty_review_folders(&mut tree, &ns);
            passes::structure::size_fttb_jbs(&mut tree, &ns);
        } else {
            passes::relocate_a::seed_feeder_route_from_review(&mut tree, &ns);
            passes::relocate_b::relocate_spatial_poles(&mut tree, &ns);
            passes::relocate_b::relocate_existing_fdts(&mut tree, &ns, &segment_names);
            passes::relocate_a::relocate_pseudo_fdt_fat(&mut tree, &ns, &segment_names);
            passes::relocate_a::relocate_olt_pop(&mut tree, &ns);
            passes::relocate_a::relocate_hdpe(&mut tree, &ns);
            passes::relocate_a::resolve_review_lines(&mut tree, &ns);
            passes::relocate_a::relocate_and_style_jbs(&mut tree, &ns);
            st.jc_moved += passes::relocate_b::relocate_big_jcs_to_subfeeder(&mut tree, &ns);
            passes::relocate_a::relocate_slack_hangers(&mut tree, &ns);
            st.styles_dropped += passes::relocate_b::rescue_fdt_filed_homepass(&mut tree, &ns);
            st.slack_snapped += passes::relocate_b::snap_stranded_slacks(&mut tree, &ns);
            st.slack_snapped += passes::relocate_b::snap_cluster_slacks_to_anchor(&mut tree, &ns);
            st.boundaries += passes::relocate_a::relocate_review_boundaries_info(&mut tree, &ns);
            st.boundaries += passes::relocate_a::relocate_review_boundaries(&mut tree, &ns);
            st.boundaries += passes::relocate_a::relocate_cluster_boundary_polygons(&mut tree, &ns);
            passes::relocate_a::route_leftover_review_points(&mut tree, &ns);
            passes::relocate_a::route_uncoded_distribution_cables(&mut tree, &ns);
            passes::relocate_a::route_fat_myrep_to_poles(&mut tree, &ns);
            passes::relocate_b::enforce_myrep_structure(&mut tree, &ns);
            passes::relocate_b::normalize_final_layout(&mut tree, &ns, doc);
            passes::relocate_b::reconcile_line_placement(&mut tree, &ns);
            st.jc_moved += passes::relocate_b::move_feeder_fats_into_line(&mut tree, &ns);
            st.styles_dropped += passes::normalize::drop_unreferenced_styles(&mut tree, &ns);
            st.styles_dropped += passes::normalize::drop_named_asset_twins(&mut tree, &ns);
            st.styles_dropped += passes::normalize::drop_unnamed_twins(&mut tree, &ns);
            st.styles_dropped += passes::normalize::home_line_groups_from_fat(&mut tree, &ns);
            st.styles_dropped += passes::normalize::drop_placeholder_twins(&mut tree, &ns);
            st.styles_dropped += passes::normalize::flatten_hp_uncover_nest(&mut tree, &ns);
            st.styles_dropped += passes::normalize::assign_fat_anchors_to_line(&mut tree, &ns);
        st.fat_anchors_rerouted += passes::normalize::route_fdt_folder_fats(&mut tree, &ns);
            st.styles_dropped += passes::normalize::normalize_pole_type_folder(&mut tree, &ns);
            st.styles_dropped += passes::normalize::flatten_level_material_folders(&mut tree, &ns);
            st.styles_dropped += passes::normalize::flatten_material_folders(&mut tree, &ns);
            st.styles_dropped += passes::normalize::rescue_review_homepass(&mut tree, &ns);
            st.cables_moved += passes::normalize::fix_misplaced_cables(&mut tree, &ns);
            passes::relocate_b::prefix_segment_fats(&mut tree, &ns, &segment_names);
            passes::structure::clean_empty_review_folders(&mut tree, &ns);
            if fdt_matches.is_empty()
                || passes::relocate_b::is_fttx_f_only(&tree, &ns, &fdt_matches)
            {
                passes::relocate_b::collapse_fttx_layout(&mut tree, &ns, doc);
            }
        }
        let (_, unidentified) = passes::finish::restyle_all_placemarks(&mut tree, &ns);
        passes::relocate_b::relocate_existing_fdts(&mut tree, &ns, &segment_names);
        st.cables_moved += passes::normalize::fix_misplaced_cables(&mut tree, &ns);
        passes::finish::dedupe_folder_names(&mut tree, &ns);
        st.jc_moved += passes::finish::route_cluster_level_poles(&mut tree, &ns);
        st.jc_moved += passes::finish::move_pole_marker_out_of_fdt_folder(&mut tree, &ns);
        st.cables_moved += passes::finish::route_illegal_feeder_cores(&mut tree, &ns);
        st.cables_moved += passes::finish::route_cables_by_capacity(&mut tree, &ns);
        st.jc_moved += passes::finish::label_untyped_subducts(&mut tree, &ns);
        st.jc_moved += passes::finish::normalize_level_containers(&mut tree, &ns);
        st.jc_moved += passes::finish::move_cluster_material_into_line(&mut tree, &ns);

        passes::finish::remove_all_empty_folders(&mut tree, &ns);

        for folder in tree.findall(&format!("{{{ns}}}Folder")) {
            if let Some(ne) = tree.child(folder, &format!("{{{ns}}}name")) {
                let f = tree.text(ne).unwrap_or("").trim().to_uppercase();
                if f == "REVIEW" {
                    st.review_kept = true;
                    break;
                }
            }
        }
        let _ = &mut st.review_kept;

        if !keep_duplicates {
            st.dup_points += passes::finish::drop_default_named_twins(&mut tree, &ns);
            let (dp, dl) = passes::finish::remove_duplicates(&mut tree, &ns);
            st.dup_points += dp;
            st.dup_lines += dl;
            st.slack_removed += passes::finish::dedup_slack_hangers(&mut tree, &ns);
        }
        passes::finish::remove_all_empty_folders(&mut tree, &ns);

        passes::finish::name_default_geometries(&mut tree, &ns, &naming_source_paths);
        let _ = unidentified;

        let data = to_string(&tree).into_bytes();
        out.push(KmzEntry {
            name: e.name.clone(),
            is_kml: true,
            modified: e.modified,
            method: e.method,
            unix_mode: e.unix_mode,
            ext_attr: e.ext_attr,
            data,
        });
    }
    write_all(&output_kmz, &out).map_err(|e| e.to_string())?;
    Ok(Some((output_path, segment_name_owned, st)))
}

fn is_legacy_name(s: &str) -> bool {
    // legacy_re: ^[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}(?:_[A-Z0-9-]+)*$
    let bytes = s.as_bytes();
    if bytes.len() < 10 {
        return false;
    }
    for j in 0..3 {
        if !bytes[j].is_ascii_uppercase() {
            return false;
        }
    }
    if bytes[3] != b'-' {
        return false;
    }
    for j in 4..7 {
        if !bytes[j].is_ascii_uppercase() && !bytes[j].is_ascii_digit() {
            return false;
        }
    }
    if bytes[7] != b'-' {
        return false;
    }
    if bytes[8] != b'D' && bytes[8] != b'F' {
        return false;
    }
    for j in 9..11 {
        if !bytes[j].is_ascii_digit() {
            return false;
        }
    }
    let mut i = 11;
    // (?:_[A-Z0-9-]+)*
    while i < bytes.len() {
        if bytes[i] != b'_' {
            return false;
        }
        i += 1;
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_uppercase() || bytes[i].is_ascii_digit() || bytes[i] == b'-')
        {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    true
}
