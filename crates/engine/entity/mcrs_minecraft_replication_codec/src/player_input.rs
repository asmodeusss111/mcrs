use mcrs_engine_tile_delta::ViewerId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerInput {
    Backlog { viewer: ViewerId, backlog: Backlog },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backlog {
    #[default]
    Clear,
    Behind,
}
