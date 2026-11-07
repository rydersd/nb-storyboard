use serde_json::Value;
use storyboard_core::{Author, StickyFilter};

use crate::args::{StickiesArgs, StickyAddArgs, StickyCommand, StickyResolveArgs};
use crate::commands::write_author;
use crate::ops_api::{
    AddSticky, ApiError, ResolveSticky, add_sticky, parse_author, parse_kind, parse_pin,
    resolve_sticky, stickies,
};

pub fn list(args: StickiesArgs) -> Result<Value, ApiError> {
    let kind = parse_kind(args.kind)?;
    let author = args.author.map(parse_author).transpose()?;
    let pinned = args.pin.map(|pin| parse_pin(Some(pin))).transpose()?;
    stickies(
        &args.dir,
        StickyFilter {
            kind,
            author,
            pinned,
            resolved: args
                .unresolved
                .then_some(false)
                .or(args.resolved.then_some(true)),
        },
    )
}

pub fn write(command: StickyCommand, author: Option<String>) -> Result<Value, ApiError> {
    match command {
        StickyCommand::Add(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            add(args, author)
        }
        StickyCommand::Resolve(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            resolve(args, author)
        }
    }
}

fn add(args: StickyAddArgs, author: Author) -> Result<Value, ApiError> {
    add_sticky(AddSticky {
        dir: args.dir,
        base: args.base,
        text: args.text,
        kind: parse_kind(Some(args.kind))?.expect("sticky add always has a kind"),
        pin: parse_pin(args.pin)?,
        x: args.x,
        y: args.y,
        author,
    })
}

fn resolve(args: StickyResolveArgs, author: Author) -> Result<Value, ApiError> {
    resolve_sticky(ResolveSticky {
        dir: args.dir,
        base: args.base,
        id: args.id,
        answer: args.answer,
        author,
    })
}
