// vendored ax.m (1.0 mature reader + AXMinimized handling)
fn main(){
 println!("cargo:rerun-if-changed=ax.m");
 if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("macos"){
  let out=std::env::var("OUT_DIR").unwrap();
  let obj=format!("{out}/ax.o"); let lib=format!("{out}/libbridge_ax_scan.a");
  let st=std::process::Command::new("clang").args(["-fobjc-arc","-DBRIDGE_AX_LIBRARY","-c","ax.m","-o",&obj]).status().expect("clang ax.m");
  assert!(st.success(),"clang ax.m failed");
  let st=std::process::Command::new("ar").args(["crs",&lib,&obj]).status().expect("ar ax");
  assert!(st.success(),"ar ax failed");
  println!("cargo:rustc-link-search=native={out}");
  println!("cargo:rustc-link-lib=static=bridge_ax_scan");
  println!("cargo:rustc-link-lib=framework=Cocoa");
  println!("cargo:rustc-link-lib=framework=ApplicationServices");
  println!("cargo:rustc-link-lib=framework=CoreFoundation");
 }
}
