//! Generation state shared by the nodes of the syntax graph.
//!
//! A context is what a node of the graph carries: the script as far as it has
//! been written. That is
//!
//! * the **world** the script is for, which never changes;
//! * the **flow**: which variables and functions are declared at this point;
//! * the **frames**: the compound commands that are open, innermost last, each
//!   with what it interrupted and where the grammar goes on after it;
//! * the **list** and the **command** being written, inside the innermost;
//! * whether it is **dangerous**: whether any command of it could delete or
//!   change something.
//!
//! Every operation here answers whether it was possible. One that was not ends
//! the branch of the graph it was tried on.

use std::fmt;
use std::sync::Arc;

use common::IndexDraft;

use crate::graph::Thunk;
use crate::model::Argument;
use crate::model::{danger, Kind, World};
use crate::state::block::join;
use crate::state::flow::meet;
use crate::state::{
    Block, Branch, Command, Flow, Frame, Function, Last, List, Names, Shape, Stage,
};

/// How many blocks may be open at once. The graph is generative, so without a
/// cap nothing would ever stop offering another `if`.
const BLOCKS: usize = 5;

/// How many command substitutions may be open at once.
const SUBSTITUTIONS: usize = 2;

#[derive(Clone)]
pub struct Context {
    pub world: Arc<World>,
    pub flow: Flow,
    pub frames: Vec<Arc<Frame>>,
    pub list: List,
    pub command: Command,
    /// The outermost block a `break` or `return` written in this one leaves.
    jump: Option<usize>,
    /// How many arguments the function being written reads by number.
    arity: usize,
    /// Where the grammar goes on after the block that closed last.
    resume: Option<Thunk>,
    /// Whether anything written so far may delete or change something. It
    /// never becomes harmless again, wherever that was written.
    dangerous: bool,
    /// Whether a program of the directory is run from where it may be run
    /// again. No `cd` can be allowed after that.
    anchored: bool,
}

impl Context {
    pub fn new(world: Arc<World>) -> Self {
        Self {
            world,
            flow: Flow::default(),
            frames: Vec::new(),
            list: List::default(),
            command: Command::default(),
            jump: None,
            arity: 0,
            resume: None,
            dangerous: false,
            anchored: false,
        }
    }

    // -- variables ----------------------------------------------------------

    /// Every variable that may be read here, with its kind.
    pub fn readable(&self) -> impl Iterator<Item = (&str, Kind)> {
        let outer = self.world.variables.iter();

        outer
            .map(|(name, kind)| (name.as_str(), *kind))
            .chain(self.flow.readable())
    }

    /// A name for a new variable: one that neither the system nor the script
    /// has given a meaning.
    pub fn free_variable(&self) -> IndexDraft {
        let own = self.flow.kinds.keys().map(IndexDraft::lattice);

        IndexDraft::group(self.world.free_variable.clone(), own.collect())
    }

    /// A name for a new function.
    pub fn free_function(&self) -> IndexDraft {
        let own = self.flow.functions.keys().map(IndexDraft::lattice);

        IndexDraft::group(self.world.free_function.clone(), own.collect())
    }

    /// Give the target a value of `kind`. It may be read from here on.
    pub fn assign(&mut self, kind: Kind) -> bool {
        let name = std::mem::take(&mut self.command.target);

        self.flow.give_kind(&name, kind);
        self.flow.make_live(&name);

        true
    }

    /// Name the variable the command being written assigns.
    pub fn target(&mut self, name: &str) -> bool {
        self.command.target = name.to_string();

        true
    }

    /// `declare`, `local` or `readonly` of the target, which takes effect once
    /// the whole command has been read: `local a=1 b=$a` does not see the new
    /// `a`.
    pub fn declare(&mut self, kind: Kind) -> bool {
        let name = std::mem::take(&mut self.command.target);

        self.flow.give_kind(&name, kind);
        self.reserve(&name);

        self.command.declares.push(name);

        true
    }

    /// Make `name` a local of the function being written, if there is one.
    /// Outside of one `declare` is an ordinary assignment.
    fn reserve(&mut self, name: &str) {
        if self.in_function() {
            self.flow.make_local(name);
        }
    }

    /// `read` and its like, which give the target a value once they run.
    pub fn promise(&mut self, kind: Kind) -> bool {
        let name = std::mem::take(&mut self.command.target);

        self.flow.give_kind(&name, kind);
        self.command.declares.push(name);

        true
    }

    /// The end of a declaring command.
    pub fn declared(&mut self) -> bool {
        for name in std::mem::take(&mut self.command.declares) {
            self.flow.make_live(&name);
        }

        true
    }

    // -- words --------------------------------------------------------------

    /// Start another word of the same command.
    pub fn begin_word(&mut self) -> bool {
        self.command.word = Shape::Empty;
        self.command.last = Last::Nothing;
        self.command.solid = false;
        self.command.null = false;
        self.command.braced = false;
        self.command.said = Argument::default();

        true
    }

    /// Add the value of an expansion to the word.
    ///
    /// An integer is never an option. Anything else may be one if the word
    /// starts with it, or once it has fallen apart into several.
    pub fn part(&mut self, shape: Shape, last: Last) -> bool {
        let said = &mut self.command.said;

        said.is_open |= shape != Shape::Integer && (said.text.is_empty() || shape == Shape::Filled);
        said.text.push(match shape {
            Shape::Integer => '0',
            _ => danger::UNKNOWN,
        });

        self.add(shape, last)
    }

    /// Add a part to the word.
    fn add(&mut self, shape: Shape, last: Last) -> bool {
        self.command.word = self.command.word.followed_by(shape);
        self.command.last = last;
        self.command.solid |= shape == Shape::Integer;
        self.command.null = false;

        true
    }

    /// Add a piece of text written out in the script, outside of quotes.
    pub fn literal(&mut self, text: &str) -> bool {
        let said = &mut self.command.said;

        self.command.braced |= text.contains('{');

        // What a pattern matches or braces are written out as is anyone's
        // guess.
        said.is_open |= (said.text.is_empty() && text.starts_with(['*', '?', '[']))
            || (self.command.braced && (text.contains(',') || text.contains("..")));
        said.text += &unescape(text, |_| true);
        said.is_open |= said.text.starts_with('-') && text.contains(['*', '?', '[']);

        self.text(text);

        // `{,}` is no word at all.
        self.command.solid |= text.contains(|c| !"{},".contains(c));

        true
    }

    /// Add a piece of text written out between double quotes.
    pub fn quoted(&mut self, text: &str) -> bool {
        self.command.said.text += &unescape(text, |c| "$`\"\\\n".contains(c));
        self.text(text);
        self.command.solid = true;

        true
    }

    /// Add quotes nothing is read inside of, with what is between them.
    pub fn verbatim(&mut self, matched: &str) -> bool {
        let text = matched
            .split_once('\'')
            .and_then(|(_, rest)| rest.strip_suffix('\''))
            .unwrap_or_default();

        // `$'\x2d'` is a dash.
        self.command.said.is_open |= matched.contains("$'") && text.contains('\\');
        self.command.said.text += text;
        self.command.solid = true;

        self.add(Shape::Text, Last::Closed)
    }

    /// Add `{a,b}` or `{1..5}`.
    pub fn braces(&mut self, shape: Shape) -> bool {
        self.command.said.is_open = true;
        self.command.solid = true;

        self.add(shape, Last::Closed)
    }

    fn text(&mut self, text: &str) {
        let alone = self.command.word == Shape::Empty;

        let shape = if is_integer(text) {
            Shape::Integer
        } else {
            Shape::Filled
        };

        self.add(shape, Last::Literal);
        self.command.null = alone && text == "/dev/null";
    }

    /// The opening quote of a quoted part.
    pub fn open_quote(&mut self) -> bool {
        self.command.last = Last::Nothing;
        self.command.spread = false;

        true
    }

    /// The closing one. Quotes with nothing in them are a word all the same.
    pub fn close_quote(&mut self) -> bool {
        if self.command.last == Last::Nothing {
            self.add(Shape::Text, Last::Closed);
        }

        self.command.last = Last::Closed;
        self.command.solid |= !self.command.spread;

        true
    }

    /// Add a `"$@"` or anything else that may be any number of words.
    pub fn spread(&mut self, shape: Shape) -> bool {
        let solid = self.command.solid;

        self.part(shape, Last::Closed);
        self.command.solid = solid;
        self.command.spread = true;
        self.command.said.is_open = true;

        true
    }

    /// The end of the word.
    pub fn end_word(&mut self) -> bool {
        self.command.words = self.command.words.beside(self.command.word);
        self.command.arguments += usize::from(self.command.solid);

        let said = std::mem::take(&mut self.command.said);
        self.command.line.push(said);

        true
    }

    // -- commands -----------------------------------------------------------

    /// Start a command of the system.
    pub fn run(&mut self, name: &str) -> bool {
        self.command.name = name.to_string();

        true
    }

    /// Start a program of the directory the script was started in, by the way
    /// that leads to it from there.
    pub fn run_program(&mut self, path: &str) -> bool {
        self.anchored |= self.in_function() || self.in_loop();

        !self.flow.moved && self.run(path)
    }

    /// Whether a program of the directory would still be found.
    pub fn can_run_programs(&self) -> bool {
        !self.flow.moved
    }

    /// Whether going somewhere else would leave no program behind that is
    /// still to be run.
    pub fn can_move(&self) -> bool {
        !self.anchored
    }

    pub fn moved(&mut self) -> bool {
        self.flow.moved = true;

        true
    }

    /// The end of a command of the system, all of whose words are known now.
    pub fn judge(&mut self) -> bool {
        self.dangerous |= danger::is_dangerous(&self.command.name, &self.command.line);

        true
    }

    // -- arguments ----------------------------------------------------------

    /// The highest argument that may be read by number: any of them in a
    /// function, whose callers are then held to it, and in the script itself
    /// the ones it was promised.
    pub fn arguments(&self) -> usize {
        if self.in_function() {
            9
        } else {
            self.world.arguments.min(9)
        }
    }

    /// Read argument `number`, which has to be there.
    pub fn need_argument(&mut self, number: usize) -> bool {
        self.arity = self.arity.max(number);

        number <= self.arguments()
    }

    // -- blocks -------------------------------------------------------------

    pub fn block(&self) -> Option<&Block> {
        self.frames.last().map(|frame| &frame.block)
    }

    pub fn can_open(&self) -> bool {
        self.frames.len() < BLOCKS
    }

    pub fn can_substitute(&self) -> bool {
        self.substitutions() < SUBSTITUTIONS
    }

    pub fn is_substituting(&self) -> bool {
        self.substitutions() > 0
    }

    fn substitutions(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| matches!(frame.block, Block::Substitution))
            .count()
    }

    pub fn in_function(&self) -> bool {
        self.frames
            .iter()
            .any(|frame| matches!(frame.block, Block::Function { .. }))
    }

    fn in_loop(&self) -> bool {
        self.frames
            .iter()
            .any(|frame| matches!(frame.block, Block::Loop { .. }))
    }

    /// Whether nothing around this point can keep it from running, or have it
    /// run twice.
    pub fn at_top(&self) -> bool {
        self.frames.is_empty() && self.list.is_plain()
    }

    /// Open `block`, whose text is a list of commands, and go on at `resume`
    /// once it closes.
    pub fn open(&mut self, block: Block, resume: Thunk) -> bool {
        let after_paren = matches!(block, Block::Subshell | Block::Substitution);

        self.frames.push(Arc::new(Frame {
            block,
            resume,
            flow: self.flow.clone(),
            command: std::mem::take(&mut self.command),
            list: std::mem::take(&mut self.list),
            jump: self.jump.take(),
        }));

        self.begin_list(after_paren)
    }

    /// Open an `if`, at its condition.
    pub fn open_if(&mut self, resume: Thunk) -> bool {
        let block = Block::If {
            branch: Branch::Condition,
            refused: Names::default(),
            joined: None,
        };

        self.open(block, resume)
    }

    /// Open a `while` or an `until`, at its condition.
    pub fn open_loop(&mut self, until: bool, resume: Thunk) -> bool {
        let block = Block::Loop {
            stage: Stage::Condition,
            until,
            after: Names::default(),
            variable: None,
        };

        self.open(block, resume)
    }

    /// Open the body of a `for name in ...`, over words of the shape just
    /// written.
    pub fn open_for(&mut self, resume: Thunk) -> bool {
        let name = std::mem::take(&mut self.command.target);

        let kind = match (self.flow.kind(&name), self.command.words) {
            (Some(kind), _) => kind,
            (None, Shape::Filled) => Kind::Filled,
            (None, words) => words.scalar(),
        };

        // Outside of a function the loop is the only thing that can touch its
        // variable, so a later loop may use the name for something else. A
        // function runs whenever it is called, and has to say what it writes.
        let fresh = self.flow.kind(&name).is_none() && !self.in_function();

        let block = Block::Loop {
            stage: Stage::Body,
            until: false,
            after: self.flow.live.clone(),
            variable: fresh.then(|| name.clone()),
        };

        self.open(block, resume);
        self.command.target = name;

        self.assign(kind) && self.begin_list(false)
    }

    /// Open the body of a `for ((...))`, whose first part has always run.
    pub fn open_counting(&mut self, resume: Thunk) -> bool {
        let block = Block::Loop {
            stage: Stage::Body,
            until: false,
            after: self.flow.live.clone(),
            variable: None,
        };

        self.open(block, resume)
    }

    pub fn open_case(&mut self, resume: Thunk) -> bool {
        let block = Block::Case {
            before: self.flow.live.clone(),
            joined: None,
            exhaustive: false,
        };

        self.open(block, resume)
    }

    pub fn open_function(&mut self, resume: Thunk) -> bool {
        let block = Block::Function {
            name: std::mem::take(&mut self.command.target),
            returned: None,
            arity: std::mem::take(&mut self.arity),
        };

        self.open(block, resume)
    }

    fn block_mut(&mut self) -> Option<&mut Block> {
        self.frames
            .last_mut()
            .map(|frame| &mut Arc::make_mut(frame).block)
    }

    /// `then`: the condition held.
    pub fn enter_then(&mut self) -> bool {
        let live = self.flow.live.clone();

        let Some(Block::If {
            branch: branch @ Branch::Condition,
            refused,
            ..
        }) = self.block_mut()
        else {
            return false;
        };

        *branch = Branch::Then;
        *refused = live;

        self.flow.live = self.list.success();
        self.begin_list(false)
    }

    /// `elif` or `else`: every condition so far has failed.
    pub fn enter_alternative(&mut self, next: Branch) -> bool {
        let live = self.flow.live.clone();

        let Some(Block::If {
            branch: branch @ Branch::Then,
            refused,
            joined,
        }) = self.block_mut()
        else {
            return false;
        };

        *branch = next;
        *joined = Some(join(joined, &live));

        self.flow.live = refused.clone();
        self.begin_list(false)
    }

    /// `do`: the condition said to go round.
    pub fn enter_do(&mut self) -> bool {
        let live = self.flow.live.clone();
        let success = self.list.success();

        let Some(Block::Loop {
            stage: stage @ Stage::Condition,
            until,
            after,
            ..
        }) = self.block_mut()
        else {
            return false;
        };

        *stage = Stage::Body;
        *after = live;

        if !*until {
            self.flow.live = success;
        }

        self.begin_list(false)
    }

    /// A pattern of a `case`, up to its bracket.
    pub fn enter_pattern(&mut self, everything: bool) -> bool {
        let Some(Block::Case {
            before, exhaustive, ..
        }) = self.block_mut()
        else {
            return false;
        };

        *exhaustive |= everything;

        self.flow.live = before.clone();
        self.begin_list(false)
    }

    /// `;;`: the end of what a pattern does.
    pub fn leave_pattern(&mut self) -> bool {
        let live = self.flow.live.clone();

        let Some(Block::Case { joined, .. }) = self.block_mut() else {
            return false;
        };

        *joined = Some(join(joined, &live));

        true
    }

    /// Close the innermost block, and leave behind what it established.
    pub fn close(&mut self) -> bool {
        let Some(frame) = self.frames.pop() else {
            return false;
        };

        let frame = Arc::unwrap_or_clone(frame);
        let depth = self.frames.len();
        let outside = self.jump.filter(|target| *target < depth);

        self.command = frame.command;
        self.list = frame.list;
        self.list.jumps |= outside.is_some();
        self.list.after_paren = false;
        self.jump = frame.jump.into_iter().chain(outside).min();
        self.resume = Some(frame.resume);

        match frame.block {
            Block::Group => {}
            Block::Subshell | Block::Substitution => self.flow = frame.flow,
            Block::If {
                branch,
                refused,
                joined,
            } => {
                let joined = join(&joined, &self.flow.live);

                self.flow.live = match branch {
                    Branch::Else => joined,
                    _ => meet(&joined, &refused),
                };
            }
            Block::Loop {
                after, variable, ..
            } => {
                self.flow.live = after;

                if let Some(name) = variable {
                    self.flow.forget(&name);
                }
            }
            Block::Case {
                before,
                joined,
                exhaustive,
            } => {
                self.flow.live = match joined {
                    Some(joined) if exhaustive => joined,
                    _ => before,
                };
            }
            Block::Function {
                name,
                returned,
                arity,
            } => self.define(&name, returned, arity, frame.flow),
        }

        true
    }

    /// The end of a function: nothing has run yet, but what it is and what it
    /// will do is known.
    fn define(&mut self, name: &str, returned: Option<Names>, arity: usize, before: Flow) {
        let live = join(&returned, &self.flow.live);
        let locals = std::mem::replace(&mut self.flow.locals, before.locals);

        let exports: Names = Arc::new(
            live.iter()
                .filter(|name| !before.live.contains(*name) && !locals.contains(*name))
                .cloned()
                .collect(),
        );

        // A local is gone with its function, and its name is free again. What
        // the function does to its globals holds whenever it is called.
        let kinds = Arc::make_mut(&mut self.flow.kinds);
        kinds.retain(|name, _| !locals.contains(name));

        self.flow.live = before.live;

        let function = Function {
            arity: std::mem::replace(&mut self.arity, arity),
            exports,
        };

        Arc::make_mut(&mut self.flow.functions).insert(name.to_string(), function);
    }

    /// Where the grammar goes on after the block that closed last.
    pub fn resumed(&self) -> Thunk {
        self.resume.clone().expect("no block has closed")
    }

    // -- lists --------------------------------------------------------------

    pub fn begin_list(&mut self, after_paren: bool) -> bool {
        self.list = List::begin(&self.flow, after_paren);

        true
    }

    /// Start another command in the same list.
    pub fn begin_command(&mut self) -> bool {
        self.command = Command::default();

        true
    }

    pub fn pipe(&mut self) -> bool {
        self.list.pipe(&mut self.flow);

        !self.list.jumps
    }

    pub fn connect(&mut self, and: bool) -> bool {
        self.list.connect(&mut self.flow, and);

        true
    }

    pub fn end_list(&mut self) -> bool {
        self.list.end(&mut self.flow);

        true
    }

    pub fn background(&mut self) -> bool {
        self.list.background(&mut self.flow);

        !self.list.jumps
    }

    /// The start of a redirection. Bash opens the file before it runs the
    /// command, so what that establishes is not there yet.
    pub fn begin_redirection(&mut self, writes: bool) -> bool {
        self.command.writes = writes;
        self.command.outcome = self.flow.live.clone();
        self.flow.live = self.list.before_command();

        true
    }

    /// The end of one. If the file could not be opened the command does not
    /// run, and only `/dev/null` is sure to be.
    pub fn end_redirection(&mut self, is_sure: bool) -> bool {
        if is_sure || self.command.null {
            self.flow.live = std::mem::take(&mut self.command.outcome);
        }

        self.dangerous |= self.command.writes && !self.command.null;

        true
    }

    // -- calls and jumps ----------------------------------------------------

    /// The function being called, which is named by the target.
    pub fn callee(&self) -> Option<&Function> {
        self.flow.functions.get(&self.command.target)
    }

    /// The end of a call: the function has run.
    pub fn called(&mut self) -> bool {
        let Some(function) = self.callee() else {
            return false;
        };

        for name in function.exports.clone().iter() {
            self.flow.make_live(name);
        }

        true
    }

    /// The loop a `break` or `continue` written here would act on.
    pub fn enclosing_loop(&self) -> Option<usize> {
        self.enclosing(|block| {
            matches!(
                block,
                Block::Loop {
                    stage: Stage::Body,
                    ..
                }
            )
        })
    }

    /// The function a `return` written here would leave.
    pub fn enclosing_function(&self) -> Option<usize> {
        self.enclosing(|block| matches!(block, Block::Function { .. }))
    }

    /// The nearest block `wanted` picks, unless a process boundary or the
    /// condition of a loop is in the way.
    fn enclosing(&self, wanted: impl Fn(&Block) -> bool) -> Option<usize> {
        if self.list.is_piped() {
            return None;
        }

        for (position, frame) in self.frames.iter().enumerate().rev() {
            if wanted(&frame.block) {
                return Some(position);
            }

            let bounded = matches!(
                frame.block,
                Block::Subshell
                    | Block::Substitution
                    | Block::Function { .. }
                    | Block::Loop {
                        stage: Stage::Condition,
                        ..
                    }
            );

            if bounded || frame.list.is_piped() {
                return None;
            }
        }

        None
    }

    /// Leave the block at `target`.
    pub fn jump(&mut self, target: usize) -> bool {
        self.list.jumps = true;
        self.jump = Some(self.jump.map_or(target, |jump| jump.min(target)));

        let live = &self.flow.live;

        if let Block::Function { returned, .. } = &mut Arc::make_mut(&mut self.frames[target]).block
        {
            *returned = Some(join(returned, live));
        }

        true
    }
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group => write!(f, "{{ }}"),
            Self::Subshell => write!(f, "( )"),
            Self::Substitution => write!(f, "$( )"),
            Self::If { .. } => write!(f, "if"),
            Self::Loop { .. } => write!(f, "loop"),
            Self::Case { .. } => write!(f, "case"),
            Self::Function { name, .. } => write!(f, "{name}()"),
        }
    }
}

impl common::Context for Context {
    fn is_dangerous(&self) -> bool {
        self.dangerous
    }
}

/// The block `common::trace` prints after every selector.
impl fmt::Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let blocks: Vec<String> = self
            .frames
            .iter()
            .map(|frame| frame.block.to_string())
            .collect();

        let variables: Vec<String> = self
            .flow
            .kinds
            .iter()
            .map(|(name, kind)| {
                let unset = if self.flow.is_live(name) { "" } else { "?" };
                format!("{name}{unset}: {kind}")
            })
            .collect();

        let functions: Vec<String> = self
            .flow
            .functions
            .iter()
            .map(|(name, function)| format!("{name}/{}", function.arity))
            .collect();

        write!(
            f,
            "Outer            = {} variables, {} commands\n\
             Open             = {}\n\
             Variables        = {}\n\
             Functions        = {}\n\
             Dangerous        = {}",
            self.world.variables.len(),
            self.world.commands.len(),
            blocks.join(" > "),
            variables.join(", "),
            functions.join(", "),
            self.dangerous
        )
    }
}

/// `text` without the backslashes in front of the characters that `escapable`
/// picks, and without the lines they continue.
fn unescape(text: &str, escapable: impl Fn(char) -> bool) -> String {
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars();

    while let Some(character) = characters.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }

        match characters.next() {
            Some('\n') => {}
            Some(next) if escapable(next) => result.push(next),
            next => result.extend(['\\'].into_iter().chain(next)),
        }
    }

    result
}

/// Whether `text` is an integer arithmetic reads the way it is written: a
/// leading zero would make it octal, and more digits would not fit.
fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);

    text == "0"
        || (digits.len() <= 18
            && digits.starts_with(|digit: char| ('1'..='9').contains(&digit))
            && digits.bytes().all(|digit| digit.is_ascii_digit()))
}
