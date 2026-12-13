//! pivxel-cli: export, preview and edit Pivxel sprites from the terminal or a
//! build script, without opening the GUI. Every MCP tool is available through
//! `pivxel-cli run`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anstream::{eprintln, println};
use anstyle::{AnsiColor, Style};
use clap::{CommandFactory, Parser, Subcommand};
use serde_json::{json, Value};

use pivxel::canvas::{CanvasDocument, RgbaColor, StudioState};
use pivxel::export::{export_frame_png_file, export_frames, export_gif_frames_file, export_sprite_sheet_frames_file};
use pivxel::mcp::{handle_jsonrpc_value_with_outcome, tool_definitions};
use pivxel::preview::{render_preview, OnionMode, PreviewOptions, ReferenceMode};
use pivxel::project::{is_project_path, open_any, save_project};

#[derive(Debug, Parser)]
#[command(name = "pivxel-cli", version, about = "Pivxel from the command line: export, preview and edit sprites")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Create an empty sprite project
    New {
        /// Where to save it (.pivxel)
        file: PathBuf,
        /// Canvas size, WxH
        #[arg(long, default_value = "32x32")]
        size: String,
        /// Number of frames
        #[arg(long, default_value_t = 1)]
        frames: usize,
        /// Playback speed (1..24)
        #[arg(long, default_value_t = 8)]
        fps: u32,
    },
    /// Show size, frames, timing, layers and tags
    Info { file: PathBuf },
    /// Export a frame PNG, a sprite sheet and/or a GIF
    Export {
        /// A .pivxel project or a .png
        file: PathBuf,
        /// Write one frame as PNG
        #[arg(long)]
        png: Option<PathBuf>,
        /// Frame for --png (default: the active frame)
        #[arg(long)]
        frame: Option<usize>,
        /// Write a sprite sheet PNG
        #[arg(long)]
        sheet: Option<PathBuf>,
        /// Also write the sheet's .json (frame rects, durations, tags)
        #[arg(long, requires = "sheet")]
        json: bool,
        /// Sheet columns (default: one row)
        #[arg(long)]
        columns: Option<u32>,
        /// Write an animated GIF
        #[arg(long)]
        gif: Option<PathBuf>,
        /// Only this tag's frames (sheet and GIF)
        #[arg(long)]
        tag: Option<String>,
        /// Pixel scale (1..8)
        #[arg(long, default_value_t = 1)]
        scale: u32,
        /// Write a 2.5D sprite-stack turntable sprite sheet PNG (layers = Z slices)
        #[arg(long)]
        stack_sheet: Option<PathBuf>,
        /// Write a 2.5D sprite-stack spinning GIF (layers = Z slices)
        #[arg(long)]
        stack_gif: Option<PathBuf>,
        /// Number of angles for --stack-sheet / --stack-gif (default: 16)
        #[arg(long, default_value_t = 16)]
        angles: u32,
        /// Vertical thickness per layer in pixels for stack exports (1..8)
        #[arg(long, default_value_t = 1)]
        stack_step: u32,
        /// Disable depth shading on lower layers in stack exports
        #[arg(long)]
        no_shade: bool,
        /// Disable RotSprite rotation in stack exports (use plain nearest-neighbor)
        #[arg(long)]
        no_rotsprite: bool,
    },
    /// Render what Claude sees: the sprite scaled up with grid and rulers
    Preview {
        file: PathBuf,
        /// Output PNG
        #[arg(short, long)]
        out: PathBuf,
        /// Show every frame side by side
        #[arg(long)]
        all: bool,
        /// Show one frame
        #[arg(long)]
        frame: Option<usize>,
        /// Show one tag's frames
        #[arg(long)]
        tag: Option<String>,
        /// Ghost neighbouring frames: off, prev, next, both
        #[arg(long, default_value = "off")]
        onion: String,
        /// Screen pixels per sprite pixel (default: auto)
        #[arg(long)]
        scale: Option<u32>,
        /// Hide the pixel grid
        #[arg(long)]
        no_grid: bool,
        /// Repeat the sprite to check seams: off, both, x, y
        #[arg(long, default_value = "off")]
        tiled: String,
    },
    /// Call any Pivxel MCP tool on a file, then save it if it changed
    Run {
        file: PathBuf,
        /// Tool name (see `pivxel-cli tools`)
        tool: String,
        /// Tool arguments as JSON, e.g. '{"name":"idle","from":0,"to":3}'
        #[arg(default_value = "{}")]
        args: String,
        /// Save the result here instead of over the input
        #[arg(long)]
        out: Option<PathBuf>,
        /// Where to write an image the tool returns (e.g. preview)
        #[arg(long)]
        image_out: Option<PathBuf>,
    },
    /// List every tool `run` accepts
    Tools,
    /// Make a sprite from a sprite-sheet PNG: one frame per grid cell, or the
    /// frames, durations and tags of an Aseprite/TexturePacker JSON beside it
    Import {
        /// The sheet PNG
        sheet: PathBuf,
        /// Where to save the sprite (.pivxel)
        out: PathBuf,
        /// Cell size, WxH (e.g. 16x16)
        #[arg(long)]
        cell: Option<String>,
        /// Columns x rows instead of a cell size (e.g. 8x2)
        #[arg(long, conflicts_with = "cell")]
        grid: Option<String>,
        /// Top-left of the first cell, x,y
        #[arg(long, default_value = "0,0")]
        offset: String,
        /// Gap between cells, x,y
        #[arg(long, default_value = "0,0")]
        padding: String,
        /// Sheet JSON: auto (name.json beside the PNG), none, or a path
        #[arg(long, default_value = "auto")]
        json: String,
        /// Keep fully transparent cells
        #[arg(long)]
        keep_empty: bool,
    },
}

const YELLOW: Style = AnsiColor::BrightYellow.on_default().bold();
const DIM: Style = AnsiColor::Yellow.on_default();
const RED: Style = AnsiColor::BrightRed.on_default().bold();

/// "PIVXEL" in a 5-pixel-tall pixel font; each pixel prints as two blocks.
const BANNER: [&str; 5] = [
    "####  ### #   # #   # #### #   ",
    "#   #  #  #   #  # #  #    #   ",
    "####   #  #   #   #   ###  #   ",
    "#      #   # #   # #  #    #   ",
    "#     ###   #   #   # #### ####",
];

fn print_banner() {
    println!();
    for row in BANNER {
        let line: String = row.chars().map(|c| if c == '#' { "██" } else { "  " }).collect();
        println!("  {YELLOW}{}{YELLOW:#}", line.trim_end());
    }
    println!("  {DIM}pixel-art studio · v{}{DIM:#}", env!("CARGO_PKG_VERSION"));
    println!();
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Some(cmd) = cli.cmd else {
        print_banner();
        let _ = Cli::command().print_help();
        return ExitCode::SUCCESS;
    };
    match run(cmd) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{RED}error:{RED:#} {}", e);
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: Cmd) -> Result<(), String> {
    match cmd {
        Cmd::New { file, size, frames, fps } => new(&file, &size, frames, fps),
        Cmd::Info { file } => info(&open_any(&file)?),
        Cmd::Export {
            file,
            png,
            frame,
            sheet,
            json,
            columns,
            gif,
            tag,
            scale,
            stack_sheet,
            stack_gif,
            angles,
            stack_step,
            no_shade,
            no_rotsprite,
        } => {
            if png.is_none()
                && sheet.is_none()
                && gif.is_none()
                && stack_sheet.is_none()
                && stack_gif.is_none()
            {
                return Err(
                    "Nothing to export: give --png, --sheet, --gif, --stack-sheet and/or --stack-gif"
                        .into(),
                );
            }
            if !(1..=8).contains(&scale) {
                return Err("--scale must be 1..8".into());
            }
            let doc = open_any(&file)?;
            let (sheet_frames, play) = export_frames(&doc, tag.as_deref())?;
            if let Some(p) = png {
                let f = frame.unwrap_or(doc.active_frame);
                export_frame_png_file(&doc, f, scale, &p)?;
                done(&p, &format!("frame {}", f));
            }
            if let Some(p) = sheet {
                let json_path = export_sprite_sheet_frames_file(&doc, &sheet_frames, scale, columns, &p, json)?;
                done(&p, &format!("{} frames", sheet_frames.len()));
                if let Some(j) = json_path {
                    done(&j, "sheet data");
                }
            }
            if let Some(p) = gif {
                let i = export_gif_frames_file(&doc, &play, scale, &p)?;
                done(&p, &format!("{} frames, {} colors", i.frames, i.colors));
            }
            let stack_opts = pivxel::canvas::StackOptions {
                angle_deg: 0.0,
                step: stack_step.clamp(1, pivxel::canvas::stack::MAX_STACK_STEP),
                depth_shade: !no_shade,
                rotsprite: !no_rotsprite,
            };
            let stack_frame = frame.unwrap_or(doc.active_frame);
            if let Some(p) = stack_sheet {
                let (sw, sh, fw, fh) = pivxel::export::export_stack_turntable_sheet_file(
                    &doc,
                    stack_frame,
                    angles,
                    0.0,
                    stack_opts,
                    scale,
                    columns,
                    &p,
                )?;
                done(&p, &format!("{}x{} ({}x{} x {} angles)", sw, sh, fw, fh, angles));
            }
            if let Some(p) = stack_gif {
                let i = pivxel::export::export_stack_turntable_gif_file(
                    &doc,
                    stack_frame,
                    angles,
                    0.0,
                    stack_opts,
                    scale,
                    doc.fps,
                    &p,
                )?;
                done(&p, &format!("{} angles, {} colors", i.frames, i.colors));
            }
            Ok(())
        }
        Cmd::Preview { file, out, all, frame, tag, onion, scale, no_grid, tiled } => {
            let doc = open_any(&file)?;
            let frames = if let Some(t) = tag {
                doc.tag(&t)?.range()
            } else if let Some(f) = frame {
                if f >= doc.frames.len() {
                    return Err(format!("Frame {} out of range (0..{})", f, doc.frames.len()));
                }
                vec![f]
            } else if all {
                (0..doc.frames.len()).collect()
            } else {
                vec![doc.active_frame]
            };
            let onion = match onion.as_str() {
                "off" => OnionMode::Off,
                "prev" => OnionMode::Prev,
                "next" => OnionMode::Next,
                "both" => OnionMode::Both,
                o => return Err(format!("Unknown --onion '{}' (off, prev, next, both)", o)),
            };
            let tiled = pivxel::canvas::TiledMode::parse(&tiled)
                .ok_or_else(|| format!("Unknown --tiled '{}' (off, both, x, y)", tiled))?;
            let mut st = StudioState::new();
            st.doc = doc;
            let p = render_preview(
                &st,
                &PreviewOptions {
                    frames,
                    scale,
                    grid: !no_grid,
                    rulers: true,
                    reference: ReferenceMode::Off,
                    background: None,
                    columns: 4,
                    layer: None,
                    onion,
                    tiled,
                    stack: None,
                },
            )?;
            write_file(&out, &p.png)?;
            done(&out, &format!("{}x{}", p.width, p.height));
            Ok(())
        }
        Cmd::Run { file, tool, args, out, image_out } => run_tool(&file, &tool, &args, out, image_out),
        Cmd::Tools => {
            print_banner();
            for t in tool_definitions().as_array().into_iter().flatten() {
                let name = t["name"].as_str().unwrap_or("?");
                let desc = t["description"].as_str().unwrap_or("");
                let first = desc.split(". ").next().unwrap_or(desc).trim_end_matches('.');
                println!("  {YELLOW}{:<22}{YELLOW:#} {}", name, first);
            }
            Ok(())
        }
        Cmd::Import { sheet, out, cell, grid, offset, padding, json, keep_empty } => {
            import_sheet(&sheet, &out, cell.as_deref(), grid.as_deref(), &offset, &padding, &json, keep_empty)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn import_sheet(
    sheet: &Path,
    out: &Path,
    cell: Option<&str>,
    grid: Option<&str>,
    offset: &str,
    padding: &str,
    json: &str,
    keep_empty: bool,
) -> Result<(), String> {
    use pivxel::sheet_import::{build_document, find_sheet_json, parse_pair, parse_sheet_json, GridSpec, SheetImage};
    if !is_project_path(out) {
        return Err("The output is a project; give it a .pivxel name".into());
    }
    let img = SheetImage::load(sheet)?;
    let pair = |s: &str, what: &str| parse_pair(s).ok_or_else(|| format!("--{} must look like 16,16 or 16x16, got '{}'", what, s));
    let json_layout = match json {
        "none" => None,
        "auto" if cell.is_some() || grid.is_some() => None,
        "auto" => find_sheet_json(sheet),
        p => Some((PathBuf::from(p), parse_sheet_json(&std::fs::read_to_string(p).map_err(|e| format!("Can't read {}: {}", p, e))?)?)),
    };
    let (layout, source) = match json_layout {
        Some((p, l)) => (l, format!("frames from {}", p.display())),
        None => {
            let (off, pad) = (pair(offset, "offset")?, pair(padding, "padding")?);
            let spec = match (cell, grid) {
                (Some(c), _) => {
                    let (w, h) = pair(c, "cell")?;
                    GridSpec { frame_w: w, frame_h: h, offset_x: off.0, offset_y: off.1, pad_x: pad.0, pad_y: pad.1 }
                }
                (None, Some(g)) => {
                    let (c, r) = pair(g, "grid")?;
                    GridSpec::from_cells(img.width, img.height, c, r, off, pad)
                        .ok_or_else(|| format!("A {}x{} grid doesn't fit the {}x{} image", c, r, img.width, img.height))?
                }
                (None, None) => return Err("Give --cell WxH or --grid COLSxROWS (no sheet JSON found beside the PNG)".into()),
            };
            (spec.layout(img.width, img.height), format!("{}x{} cells", spec.frame_w, spec.frame_h))
        }
    };
    let (doc, report) = build_document(&img, &layout, !keep_empty)?;
    save_project(&doc, out)?;
    done(out, &format!("{}, {}", report.summary(), source));
    Ok(())
}

fn done(path: &Path, what: &str) {
    println!("{YELLOW}✓{YELLOW:#} {} {DIM}({}){DIM:#}", path.display(), what);
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(|| format!("--size must look like 32x32, got '{}'", s))?;
    let num = |v: &str| v.trim().parse::<u32>().map_err(|_| format!("Bad size '{}'", s));
    Ok((num(w)?, num(h)?))
}

fn new(file: &Path, size: &str, frames: usize, fps: u32) -> Result<(), String> {
    if !is_project_path(file) {
        return Err("Project files end in .pivxel".into());
    }
    if file.exists() {
        return Err(format!("{} already exists", file.display()));
    }
    let (w, h) = parse_size(size)?;
    let mut doc = CanvasDocument::new_canvas(w, h, RgbaColor::TRANSPARENT)?;
    for _ in 1..frames.clamp(1, 256) {
        doc.add_frame();
    }
    doc.active_frame = 0;
    doc.set_fps(fps);
    save_project(&doc, file)?;
    done(file, &format!("{}x{}, {} frame{}", w, h, doc.frames.len(), if doc.frames.len() == 1 { "" } else { "s" }));
    Ok(())
}

fn info(doc: &CanvasDocument) -> Result<(), String> {
    println!("{YELLOW}size{YELLOW:#}    {}x{}", doc.width, doc.height);
    println!("{YELLOW}fps{YELLOW:#}     {}", doc.fps);
    let layers: Vec<&str> = doc.frames[0].layers.iter().map(|l| l.name.as_str()).collect();
    println!("{YELLOW}layers{YELLOW:#}  {}", layers.join(", "));
    println!("{YELLOW}frames{YELLOW:#}  {}", doc.frames.len());
    for i in 0..doc.frames.len() {
        let tags: Vec<&str> = doc.tags_at(i).iter().map(|t| t.name.as_str()).collect();
        let custom = if doc.frames[i].duration_ms.is_some() { "*" } else { "" };
        let tag_note = if tags.is_empty() { String::new() } else { format!("  {DIM}[{}]{DIM:#}", tags.join(", ")) };
        println!("  {:>3}  {:>5} ms{}{}", i, doc.frame_duration_ms(i), custom, tag_note);
    }
    if doc.tags.is_empty() {
        println!("{YELLOW}tags{YELLOW:#}    none");
    } else {
        println!("{YELLOW}tags{YELLOW:#}");
        for t in &doc.tags {
            println!("  {:<12} {}-{}  {:?}", t.name, t.from, t.to, t.direction);
        }
    }
    Ok(())
}

fn run_tool(file: &Path, tool: &str, args: &str, out: Option<PathBuf>, image_out: Option<PathBuf>) -> Result<(), String> {
    let arguments: Value = serde_json::from_str(args).map_err(|e| format!("Tool arguments are not valid JSON: {}", e))?;
    if !arguments.is_object() {
        return Err("Tool arguments must be a JSON object, e.g. '{\"fps\":12}'".into());
    }
    let state = StudioState::new_shared();
    state.lock().map_err(|_| "state lock poisoned")?.doc = open_any(file)?;

    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments }
    });
    let outcome = handle_jsonrpc_value_with_outcome(request, &state, None);
    let response = outcome.response.unwrap_or(Value::Null);
    if let Some(err) = response.get("error") {
        return Err(err["message"].as_str().unwrap_or("tool call failed").to_string());
    }
    let result = &response["result"];
    let mut failed = result["isError"].as_bool().unwrap_or(false);
    for item in result["content"].as_array().into_iter().flatten() {
        match item["type"].as_str() {
            Some("text") => {
                let text = item["text"].as_str().unwrap_or("");
                // Pretty-print JSON results, pass anything else through.
                match serde_json::from_str::<Value>(text) {
                    Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_else(|_| text.into())),
                    Err(_) => println!("{}", text),
                }
            }
            Some("image") => match &image_out {
                Some(p) => {
                    let bytes = base64_decode(item["data"].as_str().unwrap_or(""))?;
                    write_file(p, &bytes)?;
                    done(p, "image");
                }
                None => println!("{DIM}(image returned; pass --image-out <file.png> to save it){DIM:#}"),
            },
            _ => {}
        }
    }
    if failed {
        return Err(format!("{} failed", tool));
    }

    if outcome.mutated {
        let target = out.unwrap_or_else(|| file.to_path_buf());
        let g = state.lock().map_err(|_| "state lock poisoned")?;
        if is_project_path(&target) {
            save_project(&g.doc, &target)?;
            done(&target, "saved");
        } else if target.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
            if g.doc.frames.len() > 1 || g.doc.frames[0].layers.len() > 1 {
                failed = true;
            } else {
                export_frame_png_file(&g.doc, 0, 1, &target)?;
                done(&target, "saved");
            }
        } else {
            return Err(format!("Don't know how to save {}; use .pivxel or .png", target.display()));
        }
        if failed {
            return Err(format!(
                "{} has frames or layers a PNG can't hold; pass --out <file.pivxel> to keep them",
                target.display()
            ));
        }
    }
    Ok(())
}

fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Result<u32, String> {
        Ok(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("Invalid base64 in tool image".into()),
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|&&b| b == b'=').count();
        let mut n = 0u32;
        for (i, &b) in chunk.iter().enumerate() {
            let v = if b == b'=' { 0 } else { val(b)? };
            n |= v << (18 - 6 * i);
        }
        let bytes3 = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes3[..3 - pad.min(2)]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_rows_line_up() {
        assert!(BANNER.iter().all(|r| r.len() == BANNER[0].len()));
    }

    #[test]
    fn base64_round_trip() {
        let data = b"Pivxel pixels!";
        let enc = pivxel::preview::base64_encode(data);
        assert_eq!(base64_decode(&enc).unwrap(), data);
        assert_eq!(base64_decode("Zg==").unwrap(), b"f");
    }

    #[test]
    fn size_parsing() {
        assert_eq!(parse_size("32x16").unwrap(), (32, 16));
        assert!(parse_size("32").is_err());
    }

    #[test]
    fn cli_parses_commands() {
        Cli::try_parse_from(["pivxel-cli", "export", "f.pivxel", "--sheet", "s.png", "--json", "--tag", "walk"]).unwrap();
        assert!(Cli::try_parse_from(["pivxel-cli", "export", "f.pivxel", "--json"]).is_err());
        Cli::try_parse_from(["pivxel-cli", "run", "f.pivxel", "set_tag", "{\"name\":\"a\",\"from\":0,\"to\":1}"]).unwrap();
        Cli::try_parse_from(["pivxel-cli", "import", "s.png", "s.pivxel", "--cell", "16x16", "--padding", "1"]).unwrap();
        assert!(Cli::try_parse_from(["pivxel-cli", "import", "s.png", "s.pivxel", "--cell", "16x16", "--grid", "4x1"]).is_err());
    }
}
