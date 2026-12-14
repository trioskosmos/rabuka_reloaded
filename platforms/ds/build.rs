use std::path::{Path, PathBuf};
use std::process::Command;

/// The Wonderful gcc driver needs its own bin dir (and, on this machine,
/// the msys2 runtime) on PATH or it dies with STATUS_DLL_NOT_FOUND
/// (0xC0000135) before printing anything. Prepend them for every child.
fn with_toolchain_path(cmd: &mut Command, wonderful: &Path) {
    let gcc_bin = wonderful.join("toolchain/gcc-arm-none-eabi/bin");
    let mut path = PathBuf::from(&gcc_bin);
    path.push(wonderful.join("bin"));
    if let Some(existing) = std::env::var_os("PATH") {
        let mut joined = path.into_os_string();
        joined.push(";");
        joined.push(&existing);
        cmd.env("PATH", joined);
    } else {
        cmd.env("PATH", path);
    }
}

/// `arm-none-eabi-gcc` lives next to `arm-none-eabi-gcc.exe` on Windows;
/// Command::new does not reliably append the suffix, so pick what exists.
fn tool(gcc_bin: &Path, name: &str) -> PathBuf {
    let plain = gcc_bin.join(name);
    if plain.exists() {
        return plain;
    }
    let exe = gcc_bin.join(format!("{name}.exe"));
    if exe.exists() {
        return exe;
    }
    plain
}

fn run(cmd: &mut Command, what: &str) {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("failed to run {what}: {e}"));
    if !out.status.success() {
        panic!(
            "{what} failed ({}):\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn main() {
    let wonderful = std::env::var("WONDERFUL_TOOLCHAIN").unwrap_or_else(|_| {
        // MSYS2-style /opt/wonderful only resolves inside the devkitPro
        // msys2 tree on Windows; fall back to it by its Windows path.
        let win = r"C:\devkitPro\msys2\opt\wonderful";
        if Path::new(win).exists() {
            win.to_string()
        } else {
            "/opt/wonderful".to_string()
        }
    });
    let wonderful = PathBuf::from(&wonderful);
    let blocksds = std::env::var("BLOCKSDS").unwrap_or_else(|_| {
        let win = wonderful
            .join("thirdparty/blocksds/core")
            .display()
            .to_string();
        if Path::new(&win).exists() {
            win
        } else {
            "/opt/wonderful/thirdparty/blocksds/core".to_string()
        }
    });
    let blocksds = PathBuf::from(&blocksds);
    let gcc_bin = wonderful.join("toolchain/gcc-arm-none-eabi/bin");
    let gcc = tool(&gcc_bin, "arm-none-eabi-gcc");
    let ar = tool(&gcc_bin, "arm-none-eabi-ar");

    let libnds = blocksds.join("libs/libnds");
    assert!(
        libnds.join("lib/libnds9.a").exists(),
        "libnds9.a not found under {:?}. Set BLOCKSDS to the BlocksDS core dir.",
        libnds.join("lib")
    );

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let obj = out.join("nds_shim.o");
    let archive = out.join("libnds_shim.a");

    // dswifi (local multiplayer): installed under core/libs/dswifi, or
    // in the SDK source tree at ../libs/dswifi relative to the core.
    let dswifi_lib = blocksds.join("libs/dswifi/lib");
    let dswifi_lib = if dswifi_lib.join("libdswifi9_noip.a").exists() {
        dswifi_lib
    } else {
        blocksds.join("../libs/dswifi/lib")
    };
    assert!(
        dswifi_lib.join("libdswifi9_noip.a").exists(),
        "libdswifi9_noip.a not found under {:?} (or the BlocksDS source tree). \
         The Local MP feature needs the dswifi libs installed into the SDK core.",
        dswifi_lib
    );
    let dswifi_inc = blocksds.join("libs/dswifi/include");
    let dswifi_inc = if dswifi_inc.join("dswifi9.h").exists() {
        dswifi_inc
    } else {
        blocksds.join("../libs/dswifi/include")
    };

    let inc = [
        libnds.join("include").display().to_string(),
        dswifi_inc.display().to_string(),
        wonderful
            .join("toolchain/gcc-arm-none-eabi/arm-none-eabi/include")
            .display()
            .to_string(),
    ];

    let mut cc = Command::new(&gcc);
    cc.args([
        "-c",
        "-o",
        obj.to_str().unwrap(),
        "src/nds_shim.c",
        "-mthumb-interwork",
        "-march=armv5te",
        "-mcpu=arm946e-s",
        "-DARM9",
        "-D__NDS__",
        "-D__BLOCKSDS__",
        "-Os",
    ])
    .args(inc.iter().flat_map(|p| ["-I".to_string(), p.clone()]))
    .current_dir(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    with_toolchain_path(&mut cc, &wonderful);
    run(&mut cc, "nds_shim.c compilation (arm-none-eabi-gcc)");

    let mut ar_cmd = Command::new(&ar);
    ar_cmd.args(["crs", archive.to_str().unwrap(), obj.to_str().unwrap()]);
    with_toolchain_path(&mut ar_cmd, &wonderful);
    run(&mut ar_cmd, "libnds_shim.a archive (arm-none-eabi-ar)");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=nds_shim");

    println!(
        "cargo:rustc-link-search=native={}",
        libnds.join("lib").display()
    );
    let profile = std::env::var("PROFILE").unwrap_or_default();
    println!(
        "cargo:rustc-link-lib=static={}",
        if profile == "debug" { "nds9d" } else { "nds9" }
    );
    println!(
        "cargo:rustc-link-search=native={}",
        dswifi_lib.display()
    );
    // Only the noip (local-multiplayer) dswifi build is shipped; it
    // links fine for debug too (no lwIP surface used).
    println!("cargo:rustc-link-lib=static=dswifi9_noip");
    // The BlocksDS ds_arm9.specs linker script expands $BLOCKSDS; export the
    // resolved value so the gcc link invoked by rustc inherits it even when
    // the caller did not set it in their shell.
    println!("cargo:rustc-env=BLOCKSDS={}", blocksds.display());
    println!("cargo:rerun-if-changed=src/nds_shim.c");
    println!("cargo:rerun-if-env-changed=BLOCKSDS");
    println!("cargo:rerun-if-env-changed=WONDERFUL_TOOLCHAIN");
}
