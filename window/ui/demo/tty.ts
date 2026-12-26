/** Что на терминалах макета: те же строки, что на образцах `Session*`. */
import type { Run } from '../core'

type Said = Run[]
const AGENT = { index: 4 }
const YOU = { rgb: [255, 154, 92] as [number, number, number] }
const BAR = { rgb: [41, 43, 48] as [number, number, number] }
const ADDED = { rgb: [38, 43, 62] as [number, number, number] }
const REMOVED = { rgb: [32, 33, 39] as [number, number, number] }

const run = (text: string, look: Run['look'] = {}): Run => ({ text, look })
const gap: Said = [run('')]

export function tty(session: string, cols: number): Said[] {
  const prompt = (text: string): Said[] => [[run(`❯  ${text}`.padEnd(cols), { bg: BAR })]]
  const step = (call: string, ...done: string[]): Said[] => [gap, [run('●', { fg: AGENT }), run(`  ${call}`)], ...done.map((line) => [run(`└  ${line}`, { dim: true })])]
  const diff = (sign: '+' | '-', text: string): Said => {
    const bg = sign === '+' ? ADDED : REMOVED
    const code = sign === '+' ? run(text.padEnd(cols - 5), { bg }) : run(text.padEnd(cols - 5), { bg, dim: true })
    return [run('   '), run(`${sign} `, { bg, fg: sign === '+' ? AGENT : 'default', dim: sign === '-' || undefined }), code]
  }
  const told = (text: string): Said[] => [gap, [run(`●  ${text}`)]]

  if (session === 'd85dcc7a')
    return [
      ...prompt('Возьми задачу shop-pay.3: Возврат денег'),
      ...step('Read(app/Models/Order.php, app/Services/Bank.php и ещё 10)', '12 файлов, 1 140 строк'),
      ...told('Возврат сделаю одной транзакцией: заказ блокирую, чтобы двойное нажатие не отдало деньги дважды.'),
      ...step('Write(app/Services/Refund.php)', '21 строка'),
      diff('+', 'return DB::transaction(function () use ($order, $amount) {'),
      diff('+', '    $order = Order::lockForUpdate()->findOrFail($order->id);'),
      diff('+', '    $left = $order->paid - $order->refunded;'),
      ...step('Edit(app/Http/Controllers/OrderController.php)', '+9'),
      diff('+', "'refundable' => $order->paid - $order->refunded,"),
      ...step('Write(tests/Feature/RefundTest.php)', '17 строк'),
      ...step('Bash(php artisan test --filter=RefundTest)', '17 passed (2.4s)'),
      gap,
      [run('?  Возвращать деньги сразу или после проверки менеджером?', { fg: YOU, bold: true })],
      [run('   1. Сразу: покупатель доволен, но ошибочный возврат не остановить')],
      [run('   2. После проверки: безопаснее, но ждать придётся до одного дня')],
    ]
  return [
    ...prompt('Возьми задачу shop-pay.4: Письмо с чеком'),
    ...step('Read(app/Models/Order.php, app/Models/Payment.php и ещё 4)', '6 файлов, 548 строк'),
    ...told('Письмо поставлю в очередь после записи платежа. Если почта лежит, повтор через 5 минут.'),
    ...step('Edit(app/Listeners/PaymentRecorded.php)', '+4 -1'),
    diff('-', 'Mail::to($order->email)->send(new Receipt($order));'),
    diff('+', 'Mail::to($order->email)->queue(new Receipt($order));'),
    ...step('Write(app/Mail/Receipt.php)', '15 строк'),
    ...[
      'final class Receipt extends Mailable implements ShouldQueue',
      '{',
      '    public int $tries = 4;',
      '    public int $backoff = 300;',
      '',
      '    public function content(): Content',
      '    {',
      "        return new Content(markdown: 'mail.receipt');",
      '    }',
      '}',
    ].map((line) => diff('+', line)),
    ...step('Bash(php artisan test --filter=ReceiptTest)', '3 passed (1.9s)'),
    ...step('Write(tests/Feature/ReceiptMailDownTest.php)', '14 строк'),
    gap,
    [run('■  Пишет тест без почты… 12 мин', { fg: AGENT })],
  ]
}
