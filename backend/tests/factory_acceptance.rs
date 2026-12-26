use bridge_backend::factory::{Factory, Project, Task, TaskStatus};

fn project(id: &str) -> Project {
    Project {
        id: id.into(),
        name: id.into(),
        root: "/tmp".into(),
    }
}
fn task(id: &str, project: &str) -> Task {
    Task {
        id: id.into(),
        project_id: project.into(),
        title: id.into(),
        status: TaskStatus::Pending,
    }
}

#[test]
fn rejects_duplicate_projects_and_global_task_ids_without_mutating_records() {
    let mut f = Factory::new();
    f.add_project(project("a")).unwrap();
    assert!(f.add_project(project("a")).is_err());
    f.add_project(project("b")).unwrap();
    f.add_task(task("one", "a")).unwrap();
    assert!(f.add_task(task("one", "a")).is_err());
    assert!(f.add_task(task("one", "b")).is_err());
    assert_eq!(f.project_count(), 2);
    assert_eq!(f.tasks("a").len(), 1);
    assert!(f.tasks("b").is_empty());
}

#[test]
fn rejects_missing_project_and_unknown_task() {
    let mut f = Factory::new();
    assert!(f.add_task(task("one", "absent")).is_err());
    f.add_project(project("a")).unwrap();
    assert!(f.set_status("missing", TaskStatus::InProgress).is_err());
    assert!(f.tasks("a").is_empty());
}

#[test]
fn queries_and_updates_do_not_leak_into_another_project() {
    let mut f = Factory::new();
    f.add_project(project("a")).unwrap();
    f.add_project(project("b")).unwrap();
    f.add_task(task("a-1", "a")).unwrap();
    f.add_task(task("b-1", "b")).unwrap();
    f.set_status("a-1", TaskStatus::Completed).unwrap();
    assert_eq!(f.tasks("a")[0].status, TaskStatus::Completed);
    assert_eq!(f.tasks("b")[0].status, TaskStatus::Pending);
    assert!(f.tasks("unknown").is_empty());
}

#[test]
fn status_is_the_four_state_design_without_fixed_transition_gate() {
    let mut f = Factory::new();
    f.add_project(project("a")).unwrap();
    f.add_task(task("one", "a")).unwrap();
    for status in [
        TaskStatus::Completed,
        TaskStatus::Pending,
        TaskStatus::InProgress,
        TaskStatus::Cancelled,
    ] {
        f.set_status("one", status.clone()).unwrap();
        assert_eq!(f.tasks("a")[0].status, status);
    }
}
