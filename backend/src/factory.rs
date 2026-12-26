use std::collections::HashMap;
#[derive(Debug, Clone, PartialEq)]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}
#[derive(Debug, Clone)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root: String,
    pub root: String,
}
#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub status: TaskStatus,
}
#[derive(Default)]
pub struct Factory {
    projects: HashMap<String, Project>,
    tasks: HashMap<String, Task>,
}
impl Factory {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_project(&mut self, p: Project) -> Result<(), String> {
        if self.projects.contains_key(&p.id) {
            return Err("duplicate project".into());
        }
        self.projects.insert(p.id.clone(), p);
        Ok(())
    }
    pub fn add_task(&mut self, t: Task) -> Result<(), String> {
        if !self.projects.contains_key(&t.project_id) {
            return Err("unknown project".into());
        }
        if self.tasks.contains_key(&t.id) {
            return Err("duplicate task".into());
        }
        self.tasks.insert(t.id.clone(), t);
        Ok(())
    }
    pub fn set_status(&mut self, id: &str, s: TaskStatus) -> Result<(), String> {
        self.tasks
            .get_mut(id)
            .map(|t| t.status = s)
            .ok_or_else(|| "unknown task".to_string())
    }
    pub fn tasks(&self, project_id: &str) -> Vec<&Task> {
        self.tasks
            .values()
            .filter(|t| t.project_id == project_id)
            .collect()
    }
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.get(id)
    }
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.get(id)
    }
    pub fn project_count(&self) -> usize {
        self.projects.len()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn factory_flow() {
        let mut f = Factory::new();
        f.add_project(Project {
            id: "bridge-2.0".into(),
            name: "Bridge 2.0".into(),
            root: "/tmp".into(),
            root: "/tmp".into(),
        })
        .unwrap();
        f.add_task(Task {
            id: "0203".into(),
            project_id: "bridge-2.0".into(),
            title: "工厂基础".into(),
            status: TaskStatus::Pending,
        })
        .unwrap();
        f.set_status("0203", TaskStatus::InProgress).unwrap();
        assert_eq!(f.tasks("bridge-2.0").len(), 1);
        assert!(f
            .add_task(Task {
                id: "x".into(),
                project_id: "no".into(),
                title: "t".into(),
                status: TaskStatus::Pending
            })
            .is_err());
    }
}
