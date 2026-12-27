fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    // 构建脚本运行在宿主机上，必须读取目标平台的 cfg，才能同时支持
    // “在 Windows 上原生构建”与“在 Linux/WSL 上交叉编译 Windows 目标”。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "彩梦汉化工坊");
    res.set("FileDescription", "Minecraft 整合包汉化工作台");
    res.set("ProductVersion", "1.0.0");
    res.set("FileVersion", "1.0.0");

    // 在非 Windows 宿主机上交叉编译时，winres 默认调用不带前缀的 windres/ar，
    // 这里改为 mingw-w64 的交叉工具（可通过 WINDRES / AR 环境变量覆盖）。
    if cfg!(not(windows)) {
        if std::env::var_os("WINDRES").is_none() {
            res.set_windres_path("x86_64-w64-mingw32-windres");
        }
        if std::env::var_os("AR").is_none() {
            res.set_ar_path("x86_64-w64-mingw32-ar");
        }
    }

    match res.compile() {
        Ok(()) => {
            // GNU ld 只会从静态库中按需拉取带全局符号的目标文件，而 resource.o
            // 只包含 .rsrc 节、没有全局符号，因此需要把目标文件直接交给链接器，
            // 否则图标与版本信息不会进入最终的 exe。
            if let Ok(out_dir) = std::env::var("OUT_DIR") {
                let obj = std::path::Path::new(&out_dir).join("resource.o");
                if obj.exists() {
                    println!("cargo:rustc-link-arg={}", obj.display());
                }
            }
        }
        Err(err) => eprintln!("cargo:warning=无法写入 Windows 资源: {err}"),
    }
}
