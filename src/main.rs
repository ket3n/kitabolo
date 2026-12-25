use anyhow::{Result, bail};
#[cfg(target_os = "linux")]
use kitabolo::bench;
use kitabolo::{import, library, server, setup, usage};
use std::path::Path;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => server::run(Path::new("data")),
        ["serve", dir] => server::run(Path::new(dir)),
        ["setup"] => setup::run(Path::new("data")),
        ["prepare"] => setup::prepare(Path::new("data")),
        ["prepare", dir] => setup::prepare(Path::new(dir)),
        ["usage"] => usage::show(Path::new("data")),
        ["usage", dir] => usage::show(Path::new(dir)),
        ["build", dir, sources @ ..] => library::build(
            &sources.iter().map(Path::new).collect::<Vec<_>>(),
            Path::new(dir),
        ),
        ["read", name] => import::answer_apart(|bytes| import::read(name, bytes)),
        ["sheet", number] => {
            let number = number.parse()?;
            import::answer_apart(|bytes| import::sheet(bytes, number))
        }
        #[cfg(target_os = "linux")]
        ["bench", dir] => bench::run(Path::new(dir)),
        _ => bail!(
            "use: kitabolo | kitabolo setup | kitabolo prepare [dir] | kitabolo usage [dir] | kitabolo serve <dir> | kitabolo build <dir> <books.jsonl>... | kitabolo bench <dir>"
        ),
    }
}
