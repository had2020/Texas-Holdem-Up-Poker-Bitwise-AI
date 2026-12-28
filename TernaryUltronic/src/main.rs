use input_method::input;

use crate::{manager::run_manager, worker::run_worker};

pub mod eval;
pub mod helpers;
pub mod manager;
pub mod nnet;
pub mod worker;

fn main() {
    println!("Node type Manager or Worker: \n");
    let res: String = input();
    if res.eq_ignore_ascii_case("Manager") {
        run_manager();
    } else {
        run_worker();
    }
}
