use TerimalRtdm::*;

fn main() {
    let mut app = App::new();
    let mut shell = MinifbShell::new("NNnetBrainDocter", 60, 24, 2);

    Text::new()
        .foreground(Color::BrightCyan)
        .style(Style::Bold)
        .vanish(false)
        .show(
            &mut app,
            "+--------------------------------------------------+",
            pos!(2, 1),
        );
    Text::new()
        .foreground(Color::BrightWhite)
        .vanish(false)
        .style(Style::Italic)
        .show(&mut app, "Select Model to play with. | Q: EXIT", pos!(2, 2));
    Text::new()
        .foreground(Color::BrightCyan)
        .vanish(false)
        .show(
            &mut app,
            "+--------------------------------------------------+",
            pos!(2, 3),
        );

    Text::new()
        .foreground(Color::BrightGreen)
        .vanish(false)
        .show(&mut app, "Proto-Weakling: Press 1", pos!(2, 3)); // easy level model 1 hour of training
    // There should be a funny message for each
    // medium level model 42 hours of training his name is BitwiseUltronic and he will out bet you with gold.
    // hard level model 72 hours of training called TheLastOne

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
