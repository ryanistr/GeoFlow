use regex::Regex;
use std::sync::LazyLock;

macro_rules! re {
    ($pat:expr) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
        &*RE
    }};
}

/// Short human-readable label for an issue string (mirrors `shortRemarkFor`).
pub fn short_remark_for(issue: &str) -> String {
    if re!(r"Nama item kosong").is_match(issue) {
        return "Nama item kosong".to_string();
    }
    if re!(r"Type/core cable kosong").is_match(issue) {
        return "Core kabel kosong".to_string();
    }
    if re!(r"Tube cable \(T\) tidak ditemukan").is_match(issue) {
        return "Tube kabel kosong".to_string();
    }
    if re!(r"Topology cable").is_match(issue) {
        return "Topology kabel kosong".to_string();
    }
    if re!(r"Panjang cable dalam meter").is_match(issue) {
        return "Panjang kabel kosong".to_string();
    }
    if re!(r"Core cable .*tidak termasuk kapasitas standar").is_match(issue) {
        return "Core kabel tidak standar".to_string();
    }
    if re!(r"Type Pole tidak ditemukan").is_match(issue) {
        return "Type Pole kosong".to_string();
    }
    if re!(r"Type subduct kosong").is_match(issue) {
        return "Type Subduct kosong".to_string();
    }
    if re!(r"Geometry (SUBDUCT|SEWER) harus LineString").is_match(issue) {
        return "Geometry utility salah".to_string();
    }
    if re!(r"^FDT: info type/core").is_match(issue) {
        return "Core FDT kosong".to_string();
    }
    if re!(r"^FAT: info type/core").is_match(issue) {
        return "Kapasitas FAT kosong".to_string();
    }
    if re!(r"^JOINT CLOSURE: info type/core").is_match(issue) {
        return "Core JC kosong".to_string();
    }
    if re!(r"FDT: kapasitas .*tidak termasuk standar").is_match(issue) {
        return "Core FDT tidak standar".to_string();
    }
    if re!(r"FAT: kapasitas .*tidak termasuk standar").is_match(issue) {
        return "Kapasitas FAT tidak standar".to_string();
    }
    if re!(r"JOINT CLOSURE: kapasitas .*tidak termasuk standar").is_match(issue) {
        return "Core JC tidak standar".to_string();
    }
    if re!(r"^Item duplikat").is_match(issue) {
        return "Item duplikat".to_string();
    }
    if re!(r"Level cable CLUSTER/SUBFEEDER/FEEDER").is_match(issue) {
        return "Level kabel belum jelas".to_string();
    }
    if re!(r"Section/LINE CLUSTER").is_match(issue) {
        return "Section kabel belum jelas".to_string();
    }
    if re!(r"Klasifikasi CLUSTER/SUBFEEDER/FEEDER").is_match(issue) {
        return "Asset class belum jelas".to_string();
    }
    if re!(r"Target folder material").is_match(issue) {
        return "Target folder belum jelas".to_string();
    }
    if re!(r"topology output tidak valid/kosong").is_match(issue) {
        return "Topology output kosong".to_string();
    }
    if re!(r"processed_date kosong").is_match(issue) {
        return "processed_date kosong".to_string();
    }
    if re!(r"15 standard fields").is_match(issue) {
        return "Field standar belum lengkap".to_string();
    }
    if re!(r"asset_class").is_match(issue) {
        return "asset_class tidak sesuai".to_string();
    }
    if re!(r"Urutan KML").is_match(issue) {
        return "Urutan KML salah".to_string();
    }
    if re!(r"Warna cable").is_match(issue) {
        return "Warna kabel tidak sesuai".to_string();
    }
    if re!(r"^Foldering: item tidak dikenali").is_match(issue) {
        return "Material belum dikenali".to_string();
    }
    let collapsed = re!(r"\s+").replace_all(issue, " ");
    collapsed.trim().chars().take(80).collect()
}

fn solution_for_base(s: &str) -> &'static str {
    if re!(r"Nama item kosong").is_match(s) {
        return "Isi nama item";
    }
    if re!(r"Type/core cable kosong").is_match(s) {
        return "Tambah 48C/4T";
    }
    if re!(r"Tube cable \(T\) tidak ditemukan").is_match(s) {
        return "Tambah /4T";
    }
    if re!(r"Topology cable").is_match(s) {
        return "Tambah AE/UG";
    }
    if re!(r"Panjang cable dalam meter").is_match(s) {
        return "Tambah panjang, mis. 2118m";
    }
    if re!(r"Core cable .*tidak termasuk kapasitas standar").is_match(s) {
        return "Gunakan core standar";
    }
    if re!(r"Type Pole tidak ditemukan").is_match(s) {
        return "Tambah 7-2.5/7-3/7-4/9-4";
    }
    if re!(r"Type subduct kosong").is_match(s) {
        return "Tambah 40/34 atau 32/28";
    }
    if re!(r"Geometry (SUBDUCT|SEWER) harus LineString").is_match(s) {
        return "Ubah ke LineString";
    }
    if re!(r"^FDT: info type/core").is_match(s) {
        return "Tambah core FDT";
    }
    if re!(r"^FAT: info type/core").is_match(s) {
        return "Tambah kapasitas FAT";
    }
    if re!(r"^JOINT CLOSURE: info type/core").is_match(s) {
        return "Tambah core JC";
    }
    if re!(r"FDT: kapasitas .*tidak termasuk standar").is_match(s) {
        return "Gunakan core FDT standar";
    }
    if re!(r"FAT: kapasitas .*tidak termasuk standar").is_match(s) {
        return "Gunakan kapasitas FAT standar";
    }
    if re!(r"JOINT CLOSURE: kapasitas .*tidak termasuk standar").is_match(s) {
        return "Gunakan core JC standar";
    }
    if re!(r"^Item duplikat").is_match(s) {
        return "Periksa nama item, folder path, dan koordinat; hapus hanya item yang benar-benar duplicate";
    }
    if re!(r"Level cable CLUSTER/SUBFEEDER/FEEDER").is_match(s) {
        return "Tambah konteks CL/SF/F";
    }
    if re!(r"Section/LINE CLUSTER").is_match(s) {
        return "Tambah Snn/Dnn";
    }
    if re!(r"Klasifikasi CLUSTER/SUBFEEDER/FEEDER").is_match(s) {
        return "Cek folder/cable terkait";
    }
    if re!(r"Target folder material").is_match(s) {
        return "Lengkapi type material";
    }
    if re!(r"topology output tidak valid/kosong").is_match(s) {
        return "Isi topology";
    }
    if re!(r"processed_date kosong").is_match(s) {
        return "Generate ulang";
    }
    if re!(r"15 standard fields").is_match(s) {
        return "Generate ulang metadata";
    }
    if re!(r"asset_class").is_match(s) {
        return "Sesuaikan dengan folder";
    }
    if re!(r"Urutan KML").is_match(s) {
        return "Normalisasi KML";
    }
    if re!(r"Warna cable").is_match(s) {
        return "Auto-fix style";
    }
    if re!(r"^Foldering: item tidak dikenali").is_match(s) {
        return "Cek jenis material";
    }
    "Periksa item"
}

fn solution_for_v431(issue: &str) -> String {
    if let Some(m) =
        re!(r"(?i)Cable\s+(FEEDER|SUBFEEDER|CLUSTER)\s+harus\s+([^()]+?)\s*\(aktual\s+(\d+)C\)")
            .captures(issue)
    {
        return format!(
            "Gunakan {} untuk cable {}; level tetap mengikuti folder",
            m[2].trim(),
            m[1].to_uppercase()
        );
    }
    solution_for_base(issue).to_string()
}

fn solution_for_v433(s: &str) -> String {
    if re!(r"(?i)MANDATORY\s+(CLUSTER|SUBFEEDER|FEEDER).*?(?:TIDAK DITEMUKAN|BELUM ADA|KURANG)")
        .is_match(s)
    {
        let level = re!(r"(?i)MANDATORY\s+(CLUSTER|SUBFEEDER|FEEDER)")
            .captures(s)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            .unwrap_or("Asset Class");
        return format!(
            "Lengkapi asset mandatory {level}: cek folder {level}, material wajib, dan relasi jaringan."
        );
    }
    if re!(r"(?i)(?:OLT|POP).*?(?:TIDAK DITEMUKAN|BELUM DITEMUKAN|BELUM TERKAIT)").is_match(s) {
        return "Tambahkan atau hubungkan OLT/POP ke cable FEEDER yang benar melalui endpoint atau Joint Closure.".to_string();
    }
    if re!(r"(?i)(?:FDT|FAT|JOINT CLOSURE|JC).*?(?:TIDAK DITEMUKAN|BELUM DITEMUKAN|BELUM TERKAIT)")
        .is_match(s)
    {
        return "Periksa asset anchor terdekat dan hubungkan cable ke FDT/FAT/Joint Closure yang sesuai.".to_string();
    }
    if re!(r"(?i)(?:ANCHOR|KONEKSI|NETWORK|JARINGAN|RELATION|RELASI).*?(?:TIDAK DITEMUKAN|BELUM|TIDAK TERKAIT|AMBIGU)")
        .is_match(s)
    {
        return "Periksa endpoint cable dan asset anchor terdekat; pastikan relasi jaringan hanya mengarah ke Asset Class yang sesuai.".to_string();
    }
    if re!(r"(?i)(?:CABLE|KABEL).*?(?:KAPASITAS|CORE|\d+C).*?(?:TIDAK SESUAI|HARUS|TIDAK DIIZINKAN)")
        .is_match(s)
    {
        let level = re!(r"(?i)\b(CLUSTER|SUBFEEDER|FEEDER)\b")
            .captures(s)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str());
        return match level {
            Some("CLUSTER") => "Gunakan cable 12C atau 24C untuk CLUSTER; level folder tidak boleh diubah hanya untuk meloloskan validasi.",
            Some("SUBFEEDER") => "Gunakan cable 36C atau 48C untuk SUBFEEDER; level folder tidak boleh diubah hanya untuk meloloskan validasi.",
            Some("FEEDER") => "Gunakan cable 96C, 144C, atau 288C untuk FEEDER; level folder tidak boleh diubah hanya untuk meloloskan validasi.",
            _ => "Gunakan kapasitas cable yang diizinkan oleh Asset Class dan pastikan core di nama/metadata konsisten.",
        }
        .to_string();
    }
    if re!(r"(?i)(?:SLACK HANGER|\bSLACK\b).*?(?:AMBIGU|TOLERANSI|JARAK|ANCHOR|POLE|FDT|FAT|JC)")
        .is_match(s)
    {
        return "Letakkan Slack Hanger pada anchor yang benar: CLUSTER di FDT/FAT/JC, sedangkan SUBFEEDER/FEEDER di POLE terkait; jarak maksimum 10 m.".to_string();
    }
    if re!(r"(?i)(?:BOUNDARY|LINE).*?(?:TIDAK DITEMUKAN|BELUM DITENTUKAN|BELUM TERKAIT)").is_match(s)
    {
        return "Lengkapi BOUNDARY atau LINE yang sesuai, lalu pastikan FDT/FAT dan cable berada pada section/LINE yang sama.".to_string();
    }
    if re!(r"(?i)(?:FOLDER|FOLDERING|STRUKTUR|HIERARCHY|HIERARKI|URUTAN)").is_match(s) {
        return "Pindahkan item ke hierarchy FTTH yang benar: CLUSTER / LINE [FDT] / MATERIAL, atau SUBFEEDER/FEEDER / MATERIAL; rapikan urutan folder sesuai remark.".to_string();
    }
    if re!(r"(?i)(?:STANDARD ITEM|MATERIAL|GEOMETRY|LINESTRING|POINT|POLYGON)").is_match(s) {
        return "Sesuaikan jenis material dan geometry: perangkat memakai Point, cable/subduct/sewer memakai LineString, dan Boundary memakai Polygon.".to_string();
    }
    if re!(r"(?i)(?:SUBDUCT|SEWER).*?(?:TYPE|JENIS|KOSONG|TIDAK STANDAR)").is_match(s) {
        return "Isi jenis utility sesuai standar: Subduct 40/34 atau 32/28; pastikan geometry-nya LineString.".to_string();
    }
    if re!(r"(?i)(?:TYPE POLE|TIPE POLE)").is_match(s) {
        return "Isi tipe tiang yang valid: 7-2.5, 7-3, 7-4, atau 9-4; cek juga status NEW/EXISTING/THIRD PARTY.".to_string();
    }
    if re!(r"(?i)(?:FDT|FAT|JOINT CLOSURE|JC).*?(?:CORE|KAPASITAS|CAPACITY|TYPE).*?(?:KOSONG|TIDAK STANDAR|TIDAK SESUAI)")
        .is_match(s)
    {
        return "Isi core/kapasitas sesuai standar aset dan samakan dengan nama, metadata, serta icon aset.".to_string();
    }
    if re!(r"(?i)(?:NAMA ITEM|PLACEHOLDER|\bXXX\b|\bTBD\b|TEST ITEM)").is_match(s) {
        return "Ganti dengan nama item final sesuai format FTTH; jangan gunakan placeholder atau nama kosong.".to_string();
    }
    if re!(r"(?i)(?:DUPLIKAT|DUPLICATE)").is_match(s) {
        return "Bandingkan asset type, path, dan koordinat; hapus atau pindahkan hanya item yang benar-benar duplikat.".to_string();
    }
    if re!(r"(?i)(?:METADATA|EXTENDEDDATA|DEVICETYPE|ASSET_CLASS|PROCESSED_DATE|PROJECT PO|PROJECT YEAR)")
        .is_match(s)
    {
        return "Lengkapi metadata standar pada item dan Generate Final ulang agar nilai DEVICETYPE, asset_class, topology, project, serta processed_date dinormalisasi.".to_string();
    }
    if re!(r"(?i)(?:LEGEND STYLE|ICON|WARNA|COLOR|LINESTYLE|SCALE|WIDTH)").is_match(s) {
        return "Generate Final ulang untuk normalisasi icon, warna, scale 0.8, dan LineStyle cable width 3 sesuai standar.".to_string();
    }
    if re!(r"(?i)(?:TOPOLOGY|\bAE\b|\bUG\b|AE&UG)").is_match(s) {
        return "Isi topology AERIAL/UNDERGROUND/HYBRID dan gunakan kode AE/UG/AE&UG pada nama cable sebelum panjang meter.".to_string();
    }
    solution_for_v431(s)
}

/// Actionable remedy for an issue string (mirrors `solutionFor` through v4.35).
pub fn solution_for(issue: &str) -> String {
    let raw = issue.trim();
    let resolved_owned = solution_for_v433(issue);
    let resolved = resolved_owned.trim();
    if !resolved.is_empty() && !re!(r"(?i)^(?:periksa|cek) item$").is_match(resolved) {
        return resolved.to_string();
    }
    if !raw.is_empty() {
        format!(
            "Buka item yang memiliki remark ini, koreksi nilai atau relasi yang disebutkan: \"{raw}\". Pastikan folder, Asset Class, geometry, dan metadata item konsisten; lalu jalankan Validasi ulang."
        )
    } else {
        "Buka item terkait, lengkapi nilai wajibnya, pastikan folder/Asset Class/geometry/metadata konsisten, lalu jalankan Validasi ulang.".to_string()
    }
}

fn ftth_kml_color(rgb: &str) -> String {
    let Some(m) = re!(r"(?i)#?([0-9A-F]{6})").captures(rgb) else {
        return String::new();
    };
    let h = m[1].to_ascii_uppercase();
    format!("FF{}{}{}", &h[4..6], &h[2..4], &h[0..2])
}

fn ftth_separate_problem_solution(value: &str) -> String {
    let step1 = re!(r"(?i)([.!?])\s+Solusi\s*:").replace_all(value, "$1\nSolusi:");
    re!(r"(?i)(Masalah\s*:[^\n]*?)\s+(Solusi\s*:)")
        .replace_all(&step1, "$1\n$2")
        .into_owned()
}

fn ftth_folder_remark_v424(raw_input: &str) -> Option<String> {
    let raw = re!(r"(?i)^Struktur folder:\s*").replace(raw_input.trim(), "").trim().to_string();
    static RE_MAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)folder material "(.+?)" tidak sesuai standard "(.+?)"(?:\s+untuk\s+(\S+))?"#).unwrap()
    });
    if let Some(m) = RE_MAT.captures(&raw) {
        let actual = &m[1];
        let expected = &m[2];
        let for_class = m.get(3).map(|c| format!(" ({})", c.as_str())).unwrap_or_default();
        return Some(format!(
            "Masalah: folder material \"{actual}\" bukan nama standard{for_class}; seharusnya \"{expected}\". Solusi: ganti nama folder menjadi \"{expected}\", atau pindahkan item ke folder \"{expected}\" yang sudah ada pada asset class yang sama."
        ));
    }
    None
}

fn ftth_manual_remark_v391(issue: &str, name: &str) -> String {
    if let Some(specific) = ftth_folder_remark_v424(issue) {
        return specific;
    }
    let raw = issue.trim();
    let t = raw.to_uppercase();
    let item_name = if name.is_empty() { "item" } else { name };

    if let Some(m) = re!(r"(?i)Topology\s+(?:cable|kabel)\s+infer\s*[→>-]+\s*(AE&UG|AE|UG)").captures(raw) {
        let code = m[1].to_uppercase();
        let value = match code.as_str() {
            "AE" => "AERIAL",
            "UG" => "UNDERGROUND",
            _ => "HYBRID",
        };
        let length = re!(r"(?i)(?:-|\s)(\d+(?:[.,]\d+)?)m\s*$")
            .captures(item_name)
            .map(|c| c[1].to_string())
            .unwrap_or_else(|| "230".to_string());
        let stripped = re!(r"(?i)(?:\s*-\s*)?(?:AE&UG|AE|UG)?(?:\s*-\s*|\s+)?\d+(?:[.,]\d+)?m\s*$")
            .replace(item_name, "");
        let base = stripped.trim_end_matches(|c: char| c.is_whitespace() || c == '-');
        return format!(
            "Masalah: topology belum tersimpan; sistem hanya menginferensikan {code}. Solusi: isi metadata topology={value} dan tempatkan kode {code} tepat sebelum panjang cable. Contoh nama: \"{base}-{code}-{length}m\"."
        );
    }
    if let Some(m) = re!(r"(?i)Legend Style:\s*warna icon\s+(.+?)\s+kosong\s*[→>-]+\s*(#[0-9A-F]{6})").captures(raw) {
        let asset = m[1].trim();
        let rgb = m[2].to_uppercase();
        let kml = ftth_kml_color(&rgb);
        return format!(
            "Masalah: warna icon {asset} belum ada. Solusi: tambahkan IconStyle color sesuai standar {rgb}. Contoh KML: <IconStyle><color>{kml}</color></IconStyle> ({rgb} pada tampilan)."
        );
    }
    if let Some(m) = re!(r"(?i)Legend Style:.*?warna icon.*?(#[0-9A-F]{6})").captures(raw) {
        let rgb = m[1].to_uppercase();
        let kml = ftth_kml_color(&rgb);
        return format!(
            "Masalah: warna icon tidak sesuai standar {rgb}. Solusi: ubah IconStyle color. Contoh KML: <color>{kml}</color> ({rgb} pada tampilan)."
        );
    }
    if re!(r"ICONSTYLE|ICON SCALE|SCALE ICON|LEGEND STYLE.*SCALE").is_match(&t) {
        return "Masalah: ukuran icon belum sesuai standar. Solusi: set IconStyle scale menjadi 0.8. Contoh KML: <IconStyle><scale>0.8</scale></IconStyle>.".to_string();
    }
    if re!(r"LEGEND STYLE|ICON HREF|ICON URL|ICON KOSONG|ICON TIDAK").is_match(&t) {
        return "Masalah: icon item belum memakai simbol standar untuk jenis asetnya. Solusi: pilih icon sesuai asset type, lalu isi href pada IconStyle. Contoh: POLE memakai placemark_circle, FDT memakai cross-hairs, dan FAT memakai triangle.".to_string();
    }
    if let Some(m) = re!(r"(?i)(?:WARNA CABLE|LINESTYLE COLOR CABLE).*?(#[0-9A-F]{6})").captures(raw) {
        let rgb = m[1].to_uppercase();
        let kml = ftth_kml_color(&rgb);
        return format!(
            "Masalah: warna cable belum sesuai standar {rgb}. Solusi: ubah LineStyle color berdasarkan core/status cable. Contoh KML: <LineStyle><color>{kml}</color><width>3</width></LineStyle>."
        );
    }
    if re!(r"LINESTYLE WIDTH|LEBAR (?:CABLE|GARIS)|WIDTH CABLE").is_match(&t) {
        return "Masalah: lebar garis cable belum sesuai. Solusi: set LineStyle width menjadi 3. Contoh KML: <LineStyle><width>3</width></LineStyle>.".to_string();
    }
    if re!(r"CORE|TUBE").is_match(&t) && re!(r"(CABLE|KABEL|FORMAT)").is_match(&t) {
        return "Masalah: core/tube cable belum sesuai format. Solusi: isi jumlah core dan tube; tube = pembulatan ke atas core ÷ 12. Contoh 12C=1T, 24C=2T, 48C=4T, dan 144C=12T.".to_string();
    }
    if re!(r"PANJANG|LENGTH").is_match(&t) && re!(r"(CABLE|KABEL|FORMAT)").is_match(&t) {
        return "Masalah: panjang cable belum valid. Solusi: hitung panjang LineString dan tulis pada nama dalam meter setelah topology. Contoh: \"TST-AAK-D04-S01-C01-12C-AE-230m\".".to_string();
    }
    if re!(r"METADATA|EXTENDEDDATA|FIELD").is_match(&t) {
        return "Masalah: metadata final belum lengkap atau nilainya belum standar. Solusi: lengkapi field standar sesuai item, terutama DEVICETYPE, topology, asset_class, project_po_number, project_year, dan processed_date.".to_string();
    }
    if re!(r"FOLDER|FOLDERING|STRUKTUR").is_match(&t) {
        return "Masalah: lokasi folder item belum sesuai hierarchy FTTH. Solusi: pindahkan item ke Asset Class dan LINE yang benar. Contoh: CLUSTER / LINE A FDT 4 / DISTRIBUTION CABLE.".to_string();
    }
    format!(
        "Masalah: nilai item belum sesuai standar ({raw}). Solusi: buka {item_name}, koreksi nilai yang disebutkan, lalu jalankan Validasi ulang sampai status menjadi VALID."
    )
}

fn ftth_manual_remark_v431(issue: &str, name: &str, asset_class: &str) -> String {
    let raw = issue.trim();
    if let Some(full) =
        re!(r"(?i)Cable\s+(FEEDER|SUBFEEDER|CLUSTER)\s+harus\s+([^()]+?)\s*\(aktual\s+(\d+)C\)")
            .captures(raw)
    {
        let level = full[1].to_uppercase();
        let allowed = full[2].trim();
        let core = &full[3];
        return format!(
            "Masalah: kapasitas cable {core}C tidak sesuai level folder {level}; {level} hanya menerima {allowed}. Solusi: ganti kapasitas cable menjadi {allowed}. Level cable tetap mengikuti folder {level}."
        );
    }
    if let Some(short) =
        re!(r"(?i)^Kapasitas cable tidak sesuai level(?:\s+(FEEDER|SUBFEEDER|CLUSTER))?$")
            .captures(raw)
    {
        let level = short
            .get(1)
            .map(|m| m.as_str())
            .unwrap_or(asset_class)
            .to_uppercase();
        let allowed = match level.as_str() {
            "CLUSTER" => Some("12C/24C"),
            "SUBFEEDER" => Some("24C/36C/48C/96C"),
            "FEEDER" => Some("96C/144C/288C"),
            _ => None,
        };
        let suffix = if level.is_empty() {
            String::new()
        } else {
            format!(" {level}")
        };
        let allowed_str = allowed.unwrap_or("kapasitas yang diizinkan");
        return format!(
            "Masalah: kapasitas cable tidak sesuai level folder{suffix}. Solusi: gunakan {allowed_str}; level cable tetap mengikuti folder."
        );
    }
    ftth_manual_remark_v391(issue, name)
}

fn ftth_manual_remark(issue: &str, name: &str, asset_class: &str) -> String {
    let text = ftth_manual_remark_v431(issue, name, asset_class);
    if !re!(r"(?i)^Masalah: nilai item belum sesuai standar").is_match(&text) {
        return text;
    }
    let raw = issue.trim();
    let item_name = if name.is_empty() { "item" } else { name };
    let msg = if raw.is_empty() {
        "validasi item belum terpenuhi"
    } else {
        raw
    };
    format!(
        "Masalah: {msg}. Solusi: {} Item: {item_name}. Setelah diperbaiki, jalankan Validasi ulang.",
        solution_for(raw)
    )
}

fn ftth_cable_core_example(name: &str, core: usize) -> String {
    let trimmed = name.trim();
    let length = re!(r"(?i)(?:-|\s)(\d+(?:[.,]\d+)?)m\s*$")
        .captures(trimmed)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| "<panjang>".to_string());
    let topology = re!(r"(?i)(?:-|\s)(AE&UG|AE|UG)(?:-|\s)\d+(?:[.,]\d+)?m\s*$")
        .captures(trimmed)
        .map(|c| c[1].to_uppercase())
        .unwrap_or_else(|| "<AE/UG>".to_string());
    let stripped = re!(r"(?i)(?:\s*-\s*)?(?:AE&UG|AE|UG)?(?:\s*-\s*|\s+)?\d+(?:[.,]\d+)?m\s*$")
        .replace(trimmed, "");
    let base = stripped.trim_end_matches(|c: char| c.is_whitespace() || c == '-');
    if core > 0 {
        format!("{base}-{core}C-{topology}-{length}m")
    } else {
        format!("{base}-<CORE>C-{topology}-{length}m")
    }
}

/// Unified `"Masalah: ...\nSolusi: ..."` remark (mirrors `ftthUnifiedRemarkV392` through v4.34).
pub fn ftth_unified_remark(
    text: &str,
    name: &str,
    core: usize,
    asset_class: &str,
    _level: &str,
    _folder: &str,
) -> String {
    let raw = text.trim();
    if raw.is_empty() {
        return String::new();
    }

    let body = if re!(r"(?i)^MASALAH\s*:").is_match(raw) {
        raw.to_string()
    } else {
        let t = raw.to_uppercase();
        if re!(r"TYPE CORE.*NAMA CABLE|CORE.*BELUM TERCANTUM.*NAMA").is_match(&t) {
            let ex = ftth_cable_core_example(name, core);
            if core > 0 {
                format!(
                    "Masalah: type core {core}C belum tercantum pada nama cable. Solusi: tambahkan {core}C sebelum topology dan panjang. Contoh dari nama asli: \"{ex}\"."
                )
            } else {
                format!(
                    "Masalah: type core belum tercantum pada nama cable dan nilainya tidak dapat dideteksi. Solusi: tentukan core dari desain/metadata, lalu letakkan <CORE>C sebelum topology dan panjang. Contoh pola: \"{ex}\"."
                )
            }
        } else if re!(r"MANDATORY (?:CLUSTER|SUBFEEDER|FEEDER)").is_match(&t) {
            let lvl = re!(r"MANDATORY (CLUSTER|SUBFEEDER|FEEDER)")
                .captures(&t)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str())
                .unwrap_or_else(|| {
                    if asset_class.is_empty() {
                        "Asset Class"
                    } else {
                        asset_class
                    }
                });
            let contoh = match lvl {
                "CLUSTER" => "FDT, FAT, HOMEPASS, POLE/HANDHOLE, dan CABLE",
                "SUBFEEDER" => "JC, FDT, POLE/HANDHOLE, dan CABLE",
                _ => "OLT dan FDT",
            };
            format!(
                "Masalah: asset mandatory {lvl} belum lengkap ({raw}). Solusi: tambahkan asset yang belum ada pada folder {lvl}, lalu validasi ulang. Contoh {lvl}: {contoh}."
            )
        } else if re!(r"SLACK HANGER MANDATORY|SLACK.*(?:FDT|FAT|JC)").is_match(&t) {
            format!(
                "Masalah: Slack Hanger wajib belum ditemukan atau terlalu jauh dari FDT/FAT/JC ({raw}). Solusi: tambahkan/pindahkan Slack Hanger ke titik yang sama atau maksimal radius 1 m dari aset terkait. Contoh: FDT dan Slack Hanger menggunakan koordinat yang sama."
            )
        } else if re!(r"DUPLIKAT").is_match(&t) {
            format!(
                "Masalah: ditemukan item duplikat ({raw}). Solusi: sisakan satu Placemark yang benar untuk kombinasi jenis aset, nama, dan koordinat; hapus salinan duplikat lalu validasi ulang."
            )
        } else if re!(r"NAMA ITEM KOSONG|TANPA NAMA").is_match(&t) {
            "Masalah: nama item kosong. Solusi: isi nama sesuai asset dan urutan desain. Contoh: FDT 4, FAT 4-01, JC 01, atau POLE 001.".to_string()
        } else if re!(r"XXX|TBD|PLACEHOLDER|TEST ITEM").is_match(&t) {
            format!(
                "Masalah: nama/metadata masih memakai placeholder ({raw}). Solusi: ganti XXX, TBD, TEST, atau nilai sementara dengan identitas aset yang sebenarnya."
            )
        } else if re!(r"GEOMETRY|STANDARD ITEM").is_match(&t) {
            format!(
                "Masalah: geometry item tidak sesuai jenis aset ({raw}). Solusi: gunakan Point untuk OLT/FDT/FAT/JC/POLE/HANDHOLE/HOMEPASS/Slack Hanger dan LineString untuk cable."
            )
        } else if re!(r"FOLDER|FOLDERING|STRUKTUR|KLASIFIKASI").is_match(&t)
            || re!(r"TOPOLOGY|LEGEND STYLE|ICON|WARNA CABLE|LINESTYLE|CORE|TUBE|PANJANG|LENGTH|METADATA|EXTENDEDDATA").is_match(&t)
        {
            ftth_manual_remark(raw, name, asset_class)
        } else {
            let sol = solution_for(raw);
            let sol_str = if sol.is_empty() {
                "koreksi nilai item sesuai standar FTTH, lalu jalankan Validasi ulang sampai status menjadi VALID."
            } else {
                sol.as_str()
            };
            let raw_trimmed = raw.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
            format!("Masalah: {raw_trimmed}. Solusi: {sol_str}")
        }
    };

    let body = body.replace("Contoh FEEDER: OLT dan FDT.", "Contoh FEEDER: OLT.");
    ftth_separate_problem_solution(&body)
}

/// Sample remark prefixed with the item name (mirrors `ftthSampleRemarkV437`).
pub fn ftth_sample_remark(
    name: &str,
    folder: &str,
    core: usize,
    asset_class: &str,
    level: &str,
    issue: &str,
    _file_name: &str,
) -> String {
    let raw = issue.trim();
    if raw.is_empty() {
        return String::new();
    }
    let item = {
        let t = name.trim();
        if t.is_empty() {
            "(tanpa nama)"
        } else {
            t
        }
    };
    let mut body = ftth_unified_remark(raw, item, core, asset_class, level, folder)
        .trim()
        .to_string();
    if body.is_empty() || body.eq_ignore_ascii_case("Periksa item") || body == raw {
        body.clear();
    }
    if body.is_empty() {
        let s = solution_for(raw);
        let s = s.trim();
        if !s.is_empty() && !s.eq_ignore_ascii_case("Periksa item") {
            body = format!("Masalah: {raw}. Solusi: {s}.");
        }
    }
    if body.is_empty() {
        body = raw.to_string();
    }
    format!("{item}: {body}")
}
