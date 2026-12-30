use xa11y::AppExt;
use axuielement::AXUIElement;
use std::process::Command;
fn find(e:&AXUIElement,d:usize,ed:&mut Option<AXUIElement>,sends:&mut usize){
 if d>120{return;}
 let role=e.string_attribute("AXRole").ok().flatten().unwrap_or_default();
 let title=e.string_attribute("AXTitle").ok().flatten().unwrap_or_default();
 let desc=e.string_attribute("AXDescription").ok().flatten().unwrap_or_default();
 let label=if title.is_empty(){desc}else{title};
 if role=="AXTextArea"&&(label=="Ask ChatGPT"||label=="Work with ChatGPT"){*ed=Some(e.clone());}
 if role=="AXButton"&&label=="Send"{*sends+=1;}
 if let Ok(ch)=e.children(){for c in ch{find(&c,d+1,ed,sends);}}
}
fn main(){
 let out=Command::new("pgrep").args(["-f","ChatGPT"]).output().unwrap();
 println!("pgrep {}",String::from_utf8_lossy(&out.stdout));
 let pid: i32=std::env::args().nth(1).unwrap().parse().unwrap();
 let app=AXUIElement::from_pid(pid).expect("app");
 let _=app.set_bool_attribute("AXEnhancedUserInterface",true);
 let wins=app.element_array_attribute("AXWindows").unwrap_or_default();
 println!("windows {}",wins.len());
 for w in &wins{
  println!("minimized {:?}",w.bool_attribute("AXMinimized"));
  let mut ed=None;let mut sends=0;find(w,0,&mut ed,&mut sends);
  println!("editor {} sends {}",ed.is_some(),sends);
  if let Some(ed)=ed{
   println!("draft_len {:?}",ed.string_attribute("AXValue").ok().flatten().map(|s|s.len()));
   println!("write {:?}",ed.set_string_attribute("AXValue","BRIDGE-0122-TEST"));
   std::thread::sleep(std::time::Duration::from_secs(2));
   println!("readback_len {:?}",ed.string_attribute("AXValue").ok().flatten().map(|s|s.len()));
   let mut ed2=None;let mut s2=0;find(w,0,&mut ed2,&mut s2);println!("sends_after {}",s2);
   println!("write2 {:?}",ed.set_string_attribute("AXValue","BRIDGE-0122-TEST"));
   std::thread::sleep(std::time::Duration::from_secs(1));
   println!("draft_after {:?}",ed.string_attribute("AXValue").ok().flatten().map(|s|s.len()));
  }
 }
 // xa11y
 match xa11y::App::by_name("ChatGPT",std::time::Duration::from_secs(5)){
  Ok(app)=>{println!("xa11y app ok children {:?}",app.children().map(|c|c.len()));
   for sel in ["text_area","button[name=\"Send\"]"]{
    println!("xa11y locator {} count {:?}",sel,app.locator(sel).count());
   }}
  Err(e)=>println!("xa11y err {:?}",e),
 }
}
