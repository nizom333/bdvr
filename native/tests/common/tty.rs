//! Программы вместо `claude attach`: скрипт `sh` и текст терминалов макета (`window/ui/demo/tty.ts`).
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bdvr::proc::Cmd;
use bdvr_native::session::{Opened, Source};

/// Терминал, в котором идёт `script`; `led` — ведёт ли очередь сессию.
pub struct Script {
    pub script: String,
    pub led: Arc<AtomicBool>,
}

impl Script {
    pub fn new(script: impl Into<String>) -> Self {
        Self { script: script.into(), led: Arc::new(AtomicBool::new(true)) }
    }
}

impl Source for Script {
    fn open(&self, session: &str) -> Result<Opened, String> {
        let args = vec!["-c".into(), self.script.clone(), session.into()];
        let command = Cmd {
            program: "sh".into(),
            args,
            only: None,
            env: Vec::new(),
            dir: std::env::temp_dir(),
            timeout: Duration::from_secs(60),
        };
        let led = Arc::clone(&self.led);
        Ok(Opened { command, led: Box::new(move || Ok(led.load(Ordering::SeqCst))) })
    }
}

const BAR: &str = "48;2;41;43;48";
const ADDED: &str = "48;2;38;43;62";
const REMOVED: &str = "48;2;32;33;39";

fn ink(codes: &str, text: &str) -> String {
    format!("\x1b[{codes}m{text}\x1b[0m")
}

fn step(call: &str, done: &str) -> Vec<String> {
    let done = ink("2", &format!("└  {done}"));
    vec![String::new(), format!("{}  {call}", ink("34", "●")), done]
}

/// Строка правки: подложка тянется до края.
fn diff(sign: char, text: &str) -> String {
    let (mark, code) = match sign {
        '+' => (format!("34;{ADDED}"), ADDED.to_owned()),
        _ => (format!("2;{REMOVED}"), format!("2;{REMOVED}")),
    };
    format!("   \x1b[{mark}m{sign} \x1b[0;{code}m{text}\x1b[K\x1b[0m")
}

fn told(text: &str) -> Vec<String> {
    vec![String::new(), format!("●  {text}")]
}

fn lines(session: &str) -> Vec<String> {
    let prompt = |text: &str| vec![format!("\x1b[{BAR}m❯  {text}\x1b[K\x1b[0m")];
    if session == "d85dcc7a" {
        return [
            prompt("Возьми задачу shop-pay.3: Возврат денег"),
            step("Read(app/Models/Order.php, app/Services/Bank.php и ещё 10)", "12 файлов, 1 140 строк"),
            told("Возврат сделаю одной транзакцией: заказ блокирую, чтобы двойное нажатие не отдало деньги дважды."),
            step("Write(app/Services/Refund.php)", "21 строка"),
            vec![
                diff('+', "return DB::transaction(function () use ($order, $amount) {"),
                diff('+', "    $order = Order::lockForUpdate()->findOrFail($order->id);"),
                diff('+', "    $left = $order->paid - $order->refunded;"),
            ],
            step("Edit(app/Http/Controllers/OrderController.php)", "+9"),
            vec![diff('+', "'refundable' => $order->paid - $order->refunded,")],
            step("Write(tests/Feature/RefundTest.php)", "17 строк"),
            step("Bash(php artisan test --filter=RefundTest)", "17 passed (2.4s)"),
            vec![
                String::new(),
                ink("1;38;2;255;154;92", "?  Возвращать деньги сразу или после проверки менеджером?"),
                "   1. Сразу: покупатель доволен, но ошибочный возврат не остановить".into(),
                "   2. После проверки: безопаснее, но ждать придётся до одного дня".into(),
            ],
        ]
        .concat();
    }
    let code = [
        "final class Receipt extends Mailable implements ShouldQueue",
        "{",
        "    public int $tries = 4;",
        "    public int $backoff = 300;",
        "",
        "    public function content(): Content",
        "    {",
        "        return new Content(markdown: 'mail.receipt');",
        "    }",
        "}",
    ];
    [
        prompt("Возьми задачу shop-pay.4: Письмо с чеком"),
        step("Read(app/Models/Order.php, app/Models/Payment.php и ещё 4)", "6 файлов, 548 строк"),
        told("Письмо поставлю в очередь после записи платежа. Если почта лежит, повтор через 5 минут."),
        step("Edit(app/Listeners/PaymentRecorded.php)", "+4 -1"),
        vec![
            diff('-', "Mail::to($order->email)->send(new Receipt($order));"),
            diff('+', "Mail::to($order->email)->queue(new Receipt($order));"),
        ],
        step("Write(app/Mail/Receipt.php)", "15 строк"),
        code.iter().map(|line| diff('+', line)).collect(),
        step("Bash(php artisan test --filter=ReceiptTest)", "3 passed (1.9s)"),
        step("Write(tests/Feature/ReceiptMailDownTest.php)", "14 строк"),
        vec![String::new(), ink("34", "■  Пишет тест без почты… 12 мин")],
    ]
    .concat()
}

/// То, что на терминалах образцов `Session*`.
pub fn shown(session: &str) -> Script {
    // Текст — в одинарных кавычках оболочки: своя кавычка выходит из них и входит снова.
    let text = lines(session).join("\n").replace('\'', r"'\''");
    Script::new(format!("printf '\\033[?25l'; printf '%s' '{text}'; exec sleep 600"))
}
