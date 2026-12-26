//! Что показать о настройке: значение, откуда оно и можно ли его менять отсюда.
use bdvr::settings::{self, Entry, Layer, Origin, Value};

use super::words;

/// Настройка, как её видно в выбранных проектах.
#[derive(Clone, PartialEq, Debug)]
pub struct Seen {
    pub value: Value,
    /// Записано в файле, на который смотрят.
    pub here: Option<Value>,
    /// Что покажется, если записанное здесь убрать.
    pub under: Value,
    /// Почему отсюда не поменять.
    pub locked: Option<String>,
    /// Записано, но не действует: проверки оно ослабило бы.
    pub idle: bool,
}

/// `project` — смотрят на один проект, а не на все; `hoped` — нажатое, что ещё записывается.
pub fn seen(entry: &Entry, layers: &[Layer], project: bool, hoped: Option<&Option<Value>>) -> Seen {
    let default = settings::resolve(entry, &[]).0;
    let person = settings::written(layers, Origin::Person, entry);
    let origin = if project { Origin::Project } else { Origin::Person };
    let real = settings::written(layers, origin, entry);
    let under = if project { person.unwrap_or(default) } else { default };
    let idle = project && real.is_some() && settings::resolve(entry, layers).1 != Origin::Project;
    let here = hoped.cloned().unwrap_or(real);
    let value = here.clone().filter(|_| !idle || hoped.is_some()).unwrap_or_else(|| under.clone());
    let locked = project.then(|| lock(entry, layers, &value)).flatten();
    Seen { value, here, under, locked, idle: idle && hoped.is_none() }
}

/// Личное проекту не подвластно, а у «только усилить» может не остаться ничего сильнее.
fn lock(entry: &Entry, layers: &[Layer], value: &Value) -> Option<String> {
    if entry.personal() {
        return Some(words::PERSONAL.into());
    }
    let others: Vec<Value> = match value {
        Value::Bool(on) => vec![Value::Bool(!on)],
        _ => entry.options().iter().filter_map(|w| entry.parse(w).ok()).filter(|v| v != value).collect(),
    };
    let stuck = !others.is_empty() && !others.iter().any(|v| acts(entry, layers, v));
    (entry.only_stronger && stuck).then(|| words::STRONGER.into())
}

/// Подействует ли значение, записанное в проект. Записать можно и слабее: спрашиваем об этом само ядро.
pub fn acts(entry: &Entry, layers: &[Layer], value: &Value) -> bool {
    let text = settings::edit(None, entry, Some(value.clone())).ok().flatten().unwrap_or_default();
    let others = layers.iter().filter(|l| l.origin() != Origin::Project).cloned();
    let tried: Vec<Layer> = [settings::layer(Origin::Project, &text).0].into_iter().chain(others).collect();
    settings::resolve(entry, &tried).0 == *value
}

/// Команда, что делает то же самое; значение со знаками оболочки — в кавычках.
pub fn command(entry: &Entry, here: Option<&Value>, project: bool) -> String {
    let Some(value) = here else { return format!("bdvr config {}", entry.key) };
    let value = bdvr::words::shown(value);
    let bare = !value.is_empty() && value.chars().all(|c| c.is_alphanumeric() || "._-/,@:%+".contains(c));
    let value = if bare { value } else { format!("'{}'", value.replace('\'', r"'\''")) };
    format!("bdvr config set {} {value}{}", entry.key, if project { " --project" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str) -> &'static Entry {
        settings::find(key).expect("настройка")
    }

    fn layers(person: &str, project: &str) -> Vec<Layer> {
        vec![settings::layer(Origin::Project, project).0, settings::layer(Origin::Person, person).0]
    }

    #[test]
    fn all_projects_show_their_own_value_and_one_project_the_acting_one() {
        let (parallel, files) =
            (entry("queue.parallel"), layers(r#"{"queue":{"parallel":2}}"#, r#"{"queue":{"parallel":3}}"#));
        let all = seen(parallel, &files, false, None);
        assert_eq!((all.value, all.under, all.locked), (Value::Int(2), Value::Int(1), None));
        let one = seen(parallel, &files, true, None);
        assert_eq!((one.value, one.under), (Value::Int(3), Value::Int(2)));
        let pressed = seen(parallel, &files, true, Some(&None));
        assert_eq!((pressed.value, pressed.here), (Value::Int(2), None));
    }

    #[test]
    fn a_project_does_not_touch_what_is_personal_or_already_the_strongest() {
        let call = seen(entry("queue.call_command"), &layers("{}", "{}"), true, None);
        assert_eq!(call.locked.as_deref(), Some(words::PERSONAL));
        assert_eq!(seen(entry("queue.call_command"), &layers("{}", "{}"), false, None).locked, None);
        let review = layers(r#"{"review":{"enabled":true}}"#, r#"{"review":{"enabled":false}}"#);
        let review = seen(entry("review.enabled"), &review, true, None);
        assert_eq!((review.value, review.idle), (Value::Bool(true), true));
        assert_eq!(review.locked.as_deref(), Some(words::STRONGER));
    }

    #[test]
    fn the_command_can_be_pasted_as_it_is() {
        let prompt = Value::Text("/go {id} it's".into());
        assert_eq!(command(entry("queue.parallel"), Some(&Value::Int(2)), false), "bdvr config set queue.parallel 2");
        assert_eq!(
            command(entry("queue.ask"), Some(&Value::Bool(true)), true),
            "bdvr config set queue.ask да --project"
        );
        assert_eq!(
            command(entry("queue.prompt"), Some(&prompt), false),
            r"bdvr config set queue.prompt '/go {id} it'\''s'"
        );
        assert_eq!(command(entry("queue.ask"), None, false), "bdvr config queue.ask");
    }
}
