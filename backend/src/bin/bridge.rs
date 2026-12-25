use std::env;
use std::process::ExitCode;
fn main()->ExitCode{
 let args:Vec<String>=env::args().skip(1).collect();
 match args.first().map(|s|s.as_str()){
  Some("version")=>{println!("bridge {}",env!("CARGO_PKG_VERSION"));ExitCode::SUCCESS}
  Some("status")=>{eprintln!("status: service state unknown (no running backend queried)");ExitCode::FAILURE}
  Some("start")|Some("stop")|Some("restart")=>{eprintln!("{}: not implemented",args[0]);ExitCode::FAILURE}
  _=>{eprintln!("usage: bridge <start|stop|restart|status|version>");ExitCode::FAILURE}
 }
}
