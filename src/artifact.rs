use crate::{contract::digest, execution, run::now, workspace::*};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const EXAMPLE: &str = r#"{"units":"mm","size":[60,40,4],"bore":6,"tolerance_mm":0.01}"#;

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Plate {
    units: String,
    size: [f64; 3],
    bore: f64,
    tolerance_mm: f64,
}
impl Plate {
    pub fn load(root: &Path, path: &str) -> Result<Self> {
        ensure!(
            path.ends_with(".json") && !path.starts_with('.'),
            "select a public plate requirements JSON"
        );
        let mut p: Self = serde_json::from_str(&string(&checked(root, path)?)?)?;
        let factor = match p.units.as_str() {
            "mm" => 1.,
            "cm" => 10.,
            "in" => 25.4,
            _ => anyhow::bail!("units must be mm, cm or in"),
        };
        for v in &mut p.size {
            *v *= factor
        }
        p.bore *= factor;
        p.units = "mm".into();
        ensure!(
            p.size.iter().all(|n| (1.0..=500.).contains(n))
                && (0.001..=0.1).contains(&p.tolerance_mm),
            "invalid size or tolerance"
        );
        p.check(p.bore)?;
        Ok(p)
    }
    pub fn diameter(&self) -> f64 {
        self.bore
    }
    fn check(&self, bore: f64) -> Result<()> {
        ensure!(
            (0.5..=self.size[0].min(self.size[1]) - 1.).contains(&bore),
            "bore outside stock or too small"
        );
        Ok(())
    }
}
#[derive(Deserialize)]
struct Measurements {
    size: [f64; 3],
    mesh_size: [f64; 3],
    bore: f64,
    volume: f64,
    center: [f64; 2],
    solids: u32,
    facets: u32,
    valid: bool,
    closed: bool,
    mesh_closed: bool,
}
fn validate(target: &Plate, m: &Measurements) -> bool {
    let [w, d, h] = target.size;
    let tol = target.tolerance_mm;
    let near = |x: f64, y: f64| (x - y).abs() <= tol;
    let volume = (w * d - std::f64::consts::PI * (m.bore / 2.).powi(2)) * h;
    m.solids == 1
        && m.valid
        && m.closed
        && m.mesh_closed
        && m.facets > 0
        && near(m.bore, target.bore)
        && near(m.center[0], w / 2.)
        && near(m.center[1], d / 2.)
        && (m.volume - volume).abs() < volume * 1e-6
        && m.size.into_iter().zip(target.size).all(|(x, y)| near(x, y))
        && m.mesh_size
            .into_iter()
            .zip(target.size)
            .all(|(x, y)| near(x, y))
}
pub fn installed() -> bool {
    Path::new("/usr/lib/freecad/lib/FreeCAD.so").is_file()
        && Path::new("/usr/bin/python3").is_file()
}
fn location(session: &Path) -> Result<PathBuf> {
    checked(session, "artifacts")
}
pub fn list(session: &Path) -> Result<Vec<String>> {
    let dir = location(session)?;
    let mut ids = vec![];
    if dir.try_exists()? {
        for e in fs::read_dir(dir)?.take(65) {
            let name = e?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid artifact name"))?;
            id(&name)?;
            ids.push(name);
        }
    }
    ids.sort();
    Ok(ids)
}
fn start(session: &Path) -> Result<(tempfile::TempDir, String, Option<String>)> {
    let ids = list(session)?;
    ensure!(ids.len() < 32, "artifact budget reached");
    let dir = location(session)?;
    if !dir.try_exists()? {
        mkdir(&dir)?
    }
    let name = format!("a-{:03}", ids.len() + 1);
    Ok((tempfile::tempdir_in(session)?, name, ids.last().cloned()))
}
fn publish(session: &Path, tmp: tempfile::TempDir, mut v: Value, paths: &[&str]) -> Result<Value> {
    let mut files = vec![];
    for p in paths {
        let data = read(&checked(tmp.path(), p)?, 8 << 20)?;
        ensure!(!data.is_empty(), "empty artifact");
        files.push(json!({"path":p,"bytes":data.len(),"sha256":digest(data)}));
    }
    v["files"] = json!(files);
    v["schema_version"] = json!(1);
    v["at_ms"] = json!(now());
    create(
        &tmp.path().join("manifest.json"),
        serde_json::to_vec_pretty(&v)?,
    )?;
    let dest = location(session)?.join(v["id"].as_str().context("missing artifact ID")?);
    ensure!(!dest.try_exists()?, "artifact collision");
    fs::rename(tmp.path(), dest)?;
    Ok(v)
}
pub fn inspect(session: &Path, name: &str) -> Result<Value> {
    id(name)?;
    let dir = checked(session, &format!("artifacts/{name}"))?;
    let m: Value = serde_json::from_str(&string(&dir.join("manifest.json"))?)?;
    ensure!(
        m["id"] == name && m["schema_version"] == 1,
        "wrong artifact"
    );
    for f in m["files"].as_array().context("missing files")? {
        let bytes = read(
            &checked(&dir, f["path"].as_str().context("file path")?)?,
            8 << 20,
        )?;
        ensure!(f["sha256"] == digest(bytes), "artifact content changed");
    }
    Ok(m)
}
pub fn register(session: &Path, call: &str, path: &str, text: &str) -> Result<Value> {
    let (tmp, id, prev) = start(session)?;
    create(&tmp.path().join("source.txt"), text)?;
    publish(
        session,
        tmp,
        json!({"id":id,"previous":prev,"producer":"file.register/v1","call":call,"path":path,"type":"text/plain"}),
        &["source.txt"],
    )
}
pub fn generate(session: &Path, call: &str, target: &Plate, bore: f64) -> Result<Value> {
    target.check(bore)?;
    let (tmp, id, prev) = start(session)?;
    let dest = tmp.path();
    let [w, d, h] = target.size;
    let params = json!([w, d, h, bore]);
    execution::geometry(None, dest, &params.to_string())?;
    let report = tempfile::tempdir_in(session)?;
    execution::geometry(Some(dest), report.path(), "[]")?;
    let raw = string(&report.path().join("measured.json"))?;
    let m: Measurements = serde_json::from_str(&raw)?;
    let measured: Value = serde_json::from_str(&raw)?;
    for file in ["measured.json", "preview.svg"] {
        fs::rename(report.path().join(file), dest.join(file))?
    }
    create(
        &dest.join("requirements.json"),
        serde_json::to_vec_pretty(target)?,
    )?;
    let result = json!({"id":id,"previous":prev,"call":call,"producer":"cad.plate/v1 FreeCAD","units":"mm","axes":"XY stock, Z bore",
        "requirements":target,"parameters_mm":params,"measured":measured,"valid":validate(target,&m),
        "preview":"preview.svg","formats":["FCStd","STEP","STL","SVG"]});
    publish(
        session,
        tmp,
        result,
        &[
            "plate.FCStd",
            "plate.step",
            "plate.stl",
            "preview.svg",
            "measured.json",
            "requirements.json",
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn units_and_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        create(
            &path.join("spec.json"),
            r#"{"units":"cm","size":[6,4,0.4],"bore":0.6,"tolerance_mm":0.01}"#,
        )
        .unwrap();
        let target = Plate::load(path, "spec.json").unwrap();
        assert_eq!(target.size, [60., 40., 4.]);
        assert!(target.check(f64::NAN).is_err());
        assert!(target.check(50.).is_err());
        let a = register(path, "c1", "src/a", "original").unwrap();
        assert_eq!(inspect(path, "a-001").unwrap(), a);
        fs::write(path.join("artifacts/a-001/source.txt"), "drift").unwrap();
        assert!(inspect(path, "a-001").is_err());
    }
}
