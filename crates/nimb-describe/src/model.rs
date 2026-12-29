//! Runs the two halves of the model: one for pictures, one for phrases.

use std::{error::Error, path::Path, sync::Arc, thread};

use nimb_core::search::alike::{Numbers, Pixels, SIDE};
use rten::{Model, ModelOptions, NodeId, RunOptions, ThreadPool, Value, ValueView};

use crate::pieces::{LONGEST, Pieces};

/// The names of what goes in and comes out are part of the files.
const PICTURE: &str = "pixel_values";
const PHRASE: &str = "input_ids";
const OUTPUT: &str = "pooler_output";
/// Red, green and blue.
const COLOURS: usize = 3;
/// Pictures are looked at while nobody waits, so half of a small computer stays free.
const THREADS_FOR_PICTURES: usize = 2;
/// Somebody waits for a phrase. More threads hardly make it faster.
const THREADS_FOR_PHRASES: usize = 4;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// A half of the model.
struct Half {
    model: Model,
    input: NodeId,
    output: NodeId,
    threads: Arc<ThreadPool>,
}

impl Half {
    fn open(path: &Path, input: &str, threads: usize) -> Result<Self> {
        // Only all of them have the one for small weights, `MatMulNBits`.
        let mut options = ModelOptions::with_all_ops();
        options.prepack_weights(true);
        let model = options.load_file(path)?;
        let (input, output) = (model.node_id(input)?, model.node_id(OUTPUT)?);
        let cores = thread::available_parallelism().map_or(1, usize::from);
        let threads = Arc::new(ThreadPool::with_num_threads(cores.min(threads)));
        Ok(Self { model, input, output, threads })
    }

    /// The numbers of each thing that went in.
    fn run(&self, input: ValueView) -> Result<Vec<Numbers>> {
        let mut options = RunOptions::default();
        options.thread_pool = Some(self.threads.clone());
        let [output]: [Value; 1] =
            self.model.run_n(vec![(self.input, input.into())], [self.output], Some(options))?;
        let ([count, length], all) = output.into_shape_vec::<f32, 2>()?;
        if count * length == 0 {
            return Err("the model says nothing".into());
        }
        let numbers = all.chunks_exact(length).map(Numbers::new);
        numbers.collect::<Option<_>>().ok_or_else(|| "the model says nothing".into())
    }
}

pub struct Pictures(Half);

impl Pictures {
    pub fn open(path: &Path) -> Result<Self> {
        Half::open(path, PICTURE, THREADS_FOR_PICTURES).map(Self)
    }

    /// Several at once take less time than one after another.
    pub fn describe(&self, pictures: &[Pixels]) -> Result<Vec<Numbers>> {
        let mut input = Vec::with_capacity(pictures.len() * COLOURS * SIDE * SIDE);
        for Pixels(bytes) in pictures {
            if bytes.len() != 4 * SIDE * SIDE {
                return Err("a picture has another size".into());
            }
            // First everything red, from -1 to 1.
            for colour in 0..COLOURS {
                let own = bytes.iter().skip(colour).step_by(4);
                input.extend(own.map(|byte| f32::from(*byte) / 127.5 - 1.0));
            }
        }
        let shape = [pictures.len(), COLOURS, SIDE, SIDE];
        self.0.run(ValueView::from_shape(shape, &input)?)
    }
}

pub struct Phrases {
    half: Half,
    pieces: Pieces,
}

impl Phrases {
    pub fn open(path: &Path, pieces: &Path) -> Result<Self> {
        let pieces = Pieces::read(&std::fs::read_to_string(pieces)?);
        Ok(Self { half: Half::open(path, PHRASE, THREADS_FOR_PHRASES)?, pieces })
    }

    pub fn describe(&self, phrase: &str) -> Result<Numbers> {
        let input = self.pieces.of(phrase);
        let all = self.half.run(ValueView::from_shape([1, LONGEST], &input)?)?;
        all.into_iter().next().ok_or_else(|| "the model says nothing".into())
    }
}
