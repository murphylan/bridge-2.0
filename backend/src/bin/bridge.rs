use std::env;
fn main(){
 let args:Vec<String>=env::args().skip(1).collect();
 match args.first().map(|s|s.as_str()){
  Some("version")=>println!("bridge {}",env!("CARGO_PKG_VERSION")),
  Some("status")=>{let c=bridge_backend::config::Config::default();println!("api={} web={} nats={} heartbeat={}s",c.api_port,c.web_port,c.nats_url,c.heartbeat_secs);}
  Some("start")|Some("stop")|Some("restart")=>println!("{}: not yet implemented (0202 skeleton)",args[0]),
  _=>println!("usage: bridge <start|stop|restart|status|version>"),
 }
}
