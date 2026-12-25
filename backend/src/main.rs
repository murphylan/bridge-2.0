fn main(){let c=bridge_backend::config::Config::default();println!("bridge-backend api={} web={} nats={}",c.api_port,c.web_port,c.nats_url);}
