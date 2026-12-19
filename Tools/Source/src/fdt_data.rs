use std::collections::HashMap;
use std::sync::LazyLock;

// Site aliases belong to the deployment, not the executable.
static ALIASES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let Some(path) = std::env::var_os("GEOFLOW_ALIASES") else {
        return HashMap::new();
    };
    match std::fs::read_to_string(path) {
        Ok(data) => data
            .lines()
            .filter_map(|line| {
                let (from, to) = line.split_once('\t')?;
                let to = to.trim();
                (!from.trim().is_empty() && !to.is_empty()).then(|| (from.trim().into(), to.into()))
            })
            .collect(),
        Err(err) => {
            eprintln!("Cannot read GEOFLOW_ALIASES: {err}");
            HashMap::new()
        }
    }
});

pub fn lookup_exact(key: &str) -> Option<&'static str> {
    ALIASES.get(key).map(String::as_str)
}

pub fn lookup_norm(key: &str) -> Option<&'static str> {
    static NORMALIZED: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
        ALIASES
            .iter()
            .map(|(k, v)| (crate::organize::norm_name(k), v.as_str()))
            .collect()
    });
    NORMALIZED.get(key).copied()
}
