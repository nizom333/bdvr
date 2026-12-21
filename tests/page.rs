//! Разметка отчёта агента строками экрана: без терминала.

use bdvr::page::{lines, without};
use ratatui::style::{Color, Modifier};
use ratatui::text::Line;

fn plain(lines: &[Line]) -> Vec<String> {
    lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_owned()).collect()
}

/// Вид куска с этим текстом.
fn style_of<'a>(lines: &'a [Line], text: &str) -> &'a ratatui::style::Style {
    lines.iter().flat_map(|l| &l.spans).find(|s| s.content == text).map(|s| &s.style).unwrap()
}

#[test]
fn report_headings_are_russian_and_set_apart() {
    let out = lines("Сделал.\n## Changed\n- a.php\n## Not verified\nnone", 40);
    assert_eq!(plain(&out), ["Сделал.", "", "Изменено", "• a.php", "", "Не проверено", "none"]);
    assert_eq!(style_of(&out, "Изменено").fg, Some(Color::LightBlue));
}

#[test]
fn bold_and_code_lose_their_marks() {
    let out = lines("Поле **очень важно**: `created_at_utc` и 2 * 3", 80);
    assert_eq!(plain(&out), ["Поле очень важно: created_at_utc и 2 * 3"]);
    assert!(style_of(&out, "очень").add_modifier.contains(Modifier::BOLD));
    assert_eq!(style_of(&out, "created_at_utc").fg, Some(Color::Cyan), "подчёркивания внутри кода — его часть");
    let lone = lines("звёздочка ** одна и `кавычка", 80);
    assert_eq!(plain(&lone), ["звёздочка ** одна и `кавычка"]);
}

#[test]
fn table_is_aligned_by_width_of_letters() {
    let out = lines("| Вход | Итог |\n|---|---|\n| `ab` | да |\n| длинный вход | нет |", 40);
    assert_eq!(plain(&out), ["Вход         │ Итог", "─────────────┼─────", "ab           │ да", "длинный вход │ нет"]);
}

#[test]
fn table_too_wide_becomes_a_list() {
    let out = lines("| Вход | Итог |\n|---|---|\n| длинный вход | нет |", 12);
    assert_eq!(plain(&out), ["Вход — Итог", "• длинный", "  вход — нет"]);
}

#[test]
fn long_lines_wrap_under_their_item() {
    let out = lines("1. раз два три четыре\n   - вложенный пункт", 12);
    assert_eq!(plain(&out), ["1. раз два", "   три", "   четыре", "   • вложенн", "     ый", "     пункт"]);
    let word = lines("`очень_длинное_имя`", 6);
    assert_eq!(plain(&word), ["очень_", "длинно", "е_имя"]);
}

#[test]
fn code_block_keeps_its_indent_and_any_width_is_drawn() {
    let out = lines("```\nfn a() {\n    b();\n}\n```", 20);
    assert_eq!(plain(&out), ["fn a() {", "    b();", "}"]);
    for width in 0..6 {
        lines("| а | б |\n|---|---|\n# **ж** `к`\n- 日本語", width);
    }
}

#[test]
fn a_section_can_be_left_out() {
    let report = "## Changed\na\n## Needs a decision\nСиний?\n## Verified\nb";
    assert_eq!(without(report, "needs a decision"), "## Changed\na\n## Verified\nb");
}
