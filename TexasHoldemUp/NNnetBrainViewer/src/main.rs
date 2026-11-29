use TerimalRtdm::*;

const BORDER_LINE: &str = "+--------------------------------------------------------+";

struct BotCard {
    header: &'static str,
    quips: &'static str,
    stats: &'static str,
    border_color: Color,
    accent_color: Color,
    y_start: usize,
}

const BOTS: [BotCard; 3] = [
    BotCard {
        header: "[1] PROTO-WEAKLING             01 HRS       [ EASY ]",
        quips: "FOLDS POCKET ACES IF YOU STARE AT IT TOO HARD.",
        stats: "RISK: [XX--------]   BLUFF: [X---------]",
        border_color: Color::BrightGreen,
        accent_color: Color::Green,
        y_start: 5,
    },
    BotCard {
        header: "[2] BITWISEULTRONIC            42 HRS      [ MEDIUM ]",
        quips: "WILL OUT-BET YOU WITH GOLD AND TAX YOUR BLINDS.",
        stats: "RISK: [XXXXXX----]   BLUFF: [XXXXX-----]",
        border_color: Color::BrightYellow,
        accent_color: Color::Yellow,
        y_start: 10,
    },
    BotCard {
        header: "[3] THELASTONE                 72 HRS       [ HARD ]",
        quips: "ALREADY SOLVED YOUR HAND THREE ROUNDS AGO.",
        stats: "RISK: [XXXXXXXXXX]   BLUFF: [XXXXXXXXX-]",
        border_color: Color::BrightRed,
        accent_color: Color::Red,
        y_start: 15,
    },
];

fn draw_frame_row(app: &mut App, y: usize, color: Color) {
    Text::new()
        .foreground(color)
        .vanish(false)
        .show(app, "|", pos!(1, y));
    Text::new()
        .foreground(color)
        .vanish(false)
        .show(app, "|", pos!(58, y));
}

fn draw_bot_select_scene(app: &mut App) {
    Text::new()
        .foreground(Color::BrightCyan)
        .style(Style::Bold)
        .vanish(false)
        .show(app, BORDER_LINE, pos!(1, 0));

    draw_frame_row(app, 1, Color::BrightCyan);
    Text::new()
        .foreground(Color::BrightWhite)
        .style(Style::Bold)
        .vanish(false)
        .show(
            app,
            "NNNETBRAINDOCTER  ::  TEXAS HOLDEM AI ARENA",
            pos!(4, 1),
        );

    draw_frame_row(app, 2, Color::BrightCyan);
    Text::new()
        .foreground(Color::White)
        .style(Style::Italic)
        .vanish(false)
        .show(
            app,
            "SELECT AN OPPONENT TO CHALLENGE     [Q] [ESC] EXIT",
            pos!(4, 2),
        );

    Text::new()
        .foreground(Color::BrightCyan)
        .style(Style::Bold)
        .vanish(false)
        .show(app, BORDER_LINE, pos!(1, 3));

    Text::new().foreground(Color::Cyan).vanish(false).show(
        app,
        "OPPONENT ROSTER               TRAIN TIME   DIFFICULTY",
        pos!(3, 4),
    );

    for bot in &BOTS {
        let y = bot.y_start;

        Text::new()
            .foreground(bot.border_color)
            .vanish(false)
            .show(app, BORDER_LINE, pos!(1, y));

        draw_frame_row(app, y + 1, bot.border_color);
        Text::new()
            .foreground(bot.border_color)
            .style(Style::Bold)
            .vanish(false)
            .show(app, bot.header, pos!(3, y + 1));

        draw_frame_row(app, y + 2, bot.border_color);
        Text::new()
            .foreground(Color::BrightWhite)
            .style(Style::Italic)
            .vanish(false)
            .show(app, bot.quips, pos!(3, y + 2));

        draw_frame_row(app, y + 3, bot.border_color);
        Text::new()
            .foreground(bot.accent_color)
            .vanish(false)
            .show(app, bot.stats, pos!(3, y + 3));

        Text::new().foreground(bot.border_color).vanish(false).show(
            app,
            BORDER_LINE,
            pos!(1, y + 4),
        );
    }

    Text::new()
        .foreground(Color::BrightCyan)
        .vanish(false)
        .show(app, BORDER_LINE, pos!(1, 21));

    draw_frame_row(app, 22, Color::BrightCyan);
    Text::new()
        .foreground(Color::BrightWhite)
        .vanish(false)
        .show(
            app,
            "[1][2][3] SELECT BOT  |                |  Q: QUIT",
            pos!(4, 22),
        );

    Text::new()
        .foreground(Color::BrightCyan)
        .vanish(false)
        .show(app, BORDER_LINE, pos!(1, 23));
}

fn main() {
    let mut app = App::new();
    let mut shell = MinifbShell::new("NNnetBrainDocter", 60, 24, 3);

    draw_bot_select_scene(&mut app);
    mov_cur_to(&mut app, pos!(0, 0));

    while shell.is_open() {
        if shell.poll_input(&mut app) {
            mov_cur_to(&mut app, pos!(0, 0));

            if Key::o().pressed(&mut app, KeyType::q) || Key::o().pressed(&mut app, KeyType::Esc) {
                break;
            }
            if Key::o().pressed(&mut app, KeyType::RightArrow) {
                Mov::cur().freefloat().right(&mut app, 1);
            }
            if Key::o().pressed(&mut app, KeyType::LeftArrow) {
                Mov::cur().freefloat().left(&mut app, 1);
            }
            if Key::o().pressed(&mut app, KeyType::UpArrow) {
                Mov::cur().freefloat().up(&mut app, 1);
            }
            if Key::o().pressed(&mut app, KeyType::DownArrow) {
                Mov::cur().freefloat().down(&mut app, 1);
            }
        }

        shell.render(&app);
    }
}
