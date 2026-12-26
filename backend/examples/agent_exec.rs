use bridge_backend::executor::agent_run;
use bridge_backend::factory::{Factory, Project};
#[tokio::main]
async fn main() {
    let mut f = Factory::new();
    f.add_project(Project {
        id: "bridge-2".into(),
        name: "Bridge".into(),
        root: "/Users/murphy/work/projects/bridge-2.0".into(),
    })
    .unwrap();
    for argv in [
        vec!["git", "--version"],
        vec!["node", "--version"],
        vec!["pwd"],
    ] {
        let a: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        let r = agent_run(&f, "bridge-2", &a, 30).await.unwrap();
        println!("{} {} {}", a[0], r.exit_code, r.stdout.trim());
    }
}
