//! Defines a course generator for aural training.
//!
//! The optional `introduction` folder contains flashcards that teach notation and other material
//! explicitly before the practical lessons begin. The `patterns` folder holds short exercises that
//! introduce the basic musical patterns of the course, while the `exercises` folder holds full
//! examples. Each material folder is used to create imitation, reading, and dictation lessons. The
//! audio and a clean score are always required. Scores with syllables and separate target and
//! backing audio are optional.

use anyhow::{Context, Error, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use strum::Display;
use ustr::Ustr;
use vfs::VfsPath;

use crate::data::{
    AuralTrainingAsset, CourseManifest, ExerciseAsset, ExerciseManifest, ExerciseType,
    GenerateManifests, GeneratedCourse, LessonManifest, NormalizePaths, UserPreferences,
    normalize_path,
};

use super::with_suffix;

/// The folder containing the introduction flashcards.
const INTRODUCTION_FOLDER: &str = "introduction";

/// The suffix of a flashcard front.
const INTRODUCTION_FRONT_SUFFIX: &str = ".front.md";

/// The suffix of an optional flashcard back.
const INTRODUCTION_BACK_SUFFIX: &str = ".back.md";

/// The suffix of an optional JSON file overriding a flashcard name.
const INTRODUCTION_NAME_SUFFIX: &str = ".name.json";

/// The suffix of the audio file for an exercise.
const AUDIO_SUFFIX: &str = ".mp3";

/// The suffix of the clean score for an exercise.
const SCORE_SUFFIX: &str = ".png";

/// The suffix of a score using do-based minor solfège.
const DO_BASED_MINOR_SUFFIX: &str = ".do-based-minor.png";

/// The suffix of a score using la-based minor solfège.
const LA_BASED_MINOR_SUFFIX: &str = ".la-based-minor.png";

/// The suffix of a score using fixed do solfège.
const FIXED_DO_SUFFIX: &str = ".fixed-do.png";

/// The suffix of a score using takadimi syllables.
const TAKADIMI_SUFFIX: &str = ".takadimi.png";

/// The suffix of the audio containing only the line the student performs.
const TARGET_SUFFIX: &str = ".target.mp3";

/// The suffix of the backing track with the student's line removed.
const BACKING_SUFFIX: &str = ".backing.mp3";

/// A solfège system.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum SolfegeSystem {
    /// Movable Do with Do-based minor (Do is the tonic of the minor and every mode).
    DoBasedMinor,

    /// Movable Do with La-based minor (La is the tonic of the minor voice).
    LaBasedMinor,

    /// Fixed Do (C is Do in every key and mode).
    FixedDo,
}

/// The configuration used to generate an aural training course.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct AuralTrainingConfig {
    /// The dependencies on other aural training courses. Specifying these dependencies here instead
    /// of the [CourseManifest] allows Trane to generate more fine-grained dependencies.
    #[serde(default)]
    pub aural_training_dependencies: Vec<Ustr>,

    /// The preferred solfège system for this course. Some courses have a preference, such as
    /// using do-based minor to hear the tonic as do in both major and minor.
    pub preferred_solfege: Option<SolfegeSystem>,
}

/// The folder from which an aural training lesson takes its exercises.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Material {
    /// Short exercises that introduce the basic patterns of the material.
    Patterns,

    /// Full examples that apply the patterns to complete exercises.
    Exercises,
}

impl Material {
    /// Returns the name of the folder containing exercises of this material.
    fn folder(self) -> &'static str {
        match self {
            Self::Patterns => "patterns",
            Self::Exercises => "exercises",
        }
    }

    /// Returns the name of the material as used in lesson names and metadata.
    fn name(self) -> &'static str {
        match self {
            Self::Patterns => "Patterns",
            Self::Exercises => "Exercises",
        }
    }
}

/// The types of aural training lessons that can be generated.
#[derive(Clone, Copy, Debug, Deserialize, Display, Eq, PartialEq, Serialize)]
pub enum AuralTrainingLessonType {
    /// The student sees the score with syllables and hears the audio and imitates the exercise.
    Imitation,

    /// The student reads the clean score, with the answer available for comparison.
    Reading,

    /// The student listens to the audio and sings the answer, with the score available for
    /// comparison.
    Dictation,
}

impl AuralTrainingLessonType {
    /// Returns the name of the lesson type as used in lesson IDs and metadata.
    fn id(self) -> &'static str {
        match self {
            Self::Imitation => "imitation",
            Self::Reading => "reading",
            Self::Dictation => "dictation",
        }
    }

    /// Returns the name of the lesson type as used in lesson names.
    fn name(self) -> &'static str {
        match self {
            Self::Imitation => "Imitation",
            Self::Reading => "Reading",
            Self::Dictation => "Dictation",
        }
    }
}

/// An enum representing a type of file that can be found in an aural training course directory.
#[derive(Clone, Debug, Eq, PartialEq)]
enum AuralTrainingFile {
    /// The file containing the audio for the exercise with the given short ID.
    Audio(String),

    /// The file containing the clean score for the exercise with the given short ID.
    Score(String),

    /// The file containing the score with do-based minor solfège for the exercise with the given
    /// short ID.
    DoBasedMinor(String),

    /// The file containing the score with la-based minor solfège for the exercise with the given
    /// short ID.
    LaBasedMinor(String),

    /// The file containing the score with fixed do solfège for the exercise with the given short
    /// ID.
    FixedDo(String),

    /// The file containing the score with takadimi syllables for the exercise with the given short
    /// ID.
    Takadimi(String),

    /// The file containing the audio for only the line the student performs in the exercise with
    /// the given short ID.
    Target(String),

    /// The file containing the backing track with the student's line removed from the exercise
    /// with the given short ID.
    Backing(String),

    /// The file containing the front of the flashcard for the exercise with the given short ID.
    IntroductionFront(String),

    /// The file containing the back of the flashcard for the exercise with the given short ID.
    IntroductionBack(String),

    /// The file containing the name of the flashcard for the exercise with the given short ID.
    IntroductionName(String),
}

impl AuralTrainingFile {
    /// Returns the short ID encoded in the filename.
    fn short_id(&self) -> &str {
        match self {
            AuralTrainingFile::Audio(short_id)
            | AuralTrainingFile::Score(short_id)
            | AuralTrainingFile::DoBasedMinor(short_id)
            | AuralTrainingFile::LaBasedMinor(short_id)
            | AuralTrainingFile::FixedDo(short_id)
            | AuralTrainingFile::Takadimi(short_id)
            | AuralTrainingFile::Target(short_id)
            | AuralTrainingFile::Backing(short_id)
            | AuralTrainingFile::IntroductionFront(short_id)
            | AuralTrainingFile::IntroductionBack(short_id)
            | AuralTrainingFile::IntroductionName(short_id) => short_id,
        }
    }

    /// Returns the filename suffix for this kind of file.
    fn suffix(&self) -> &'static str {
        match self {
            AuralTrainingFile::Audio(_) => AUDIO_SUFFIX,
            AuralTrainingFile::Score(_) => SCORE_SUFFIX,
            AuralTrainingFile::DoBasedMinor(_) => DO_BASED_MINOR_SUFFIX,
            AuralTrainingFile::LaBasedMinor(_) => LA_BASED_MINOR_SUFFIX,
            AuralTrainingFile::FixedDo(_) => FIXED_DO_SUFFIX,
            AuralTrainingFile::Takadimi(_) => TAKADIMI_SUFFIX,
            AuralTrainingFile::Target(_) => TARGET_SUFFIX,
            AuralTrainingFile::Backing(_) => BACKING_SUFFIX,
            AuralTrainingFile::IntroductionFront(_) => INTRODUCTION_FRONT_SUFFIX, // grcov-excl-line
            AuralTrainingFile::IntroductionBack(_) => INTRODUCTION_BACK_SUFFIX,   // grcov-excl-line
            AuralTrainingFile::IntroductionName(_) => INTRODUCTION_NAME_SUFFIX,   // grcov-excl-line
        }
    }
}

impl TryFrom<&str> for AuralTrainingFile {
    type Error = Error;

    /// Converts a filename to an `AuralTrainingFile` variant, including the short ID encoded in
    /// the filename.
    fn try_from(file_name: &str) -> Result<Self> {
        with_suffix(file_name, DO_BASED_MINOR_SUFFIX, Self::DoBasedMinor)
            .or_else(|| with_suffix(file_name, LA_BASED_MINOR_SUFFIX, Self::LaBasedMinor))
            .or_else(|| with_suffix(file_name, FIXED_DO_SUFFIX, Self::FixedDo))
            .or_else(|| with_suffix(file_name, TAKADIMI_SUFFIX, Self::Takadimi))
            .or_else(|| with_suffix(file_name, TARGET_SUFFIX, Self::Target))
            .or_else(|| with_suffix(file_name, BACKING_SUFFIX, Self::Backing))
            .or_else(|| {
                with_suffix(
                    file_name,
                    INTRODUCTION_FRONT_SUFFIX,
                    Self::IntroductionFront,
                )
            })
            .or_else(|| with_suffix(file_name, INTRODUCTION_BACK_SUFFIX, Self::IntroductionBack))
            .or_else(|| with_suffix(file_name, INTRODUCTION_NAME_SUFFIX, Self::IntroductionName))
            .or_else(|| with_suffix(file_name, AUDIO_SUFFIX, Self::Audio))
            .or_else(|| with_suffix(file_name, SCORE_SUFFIX, Self::Score))
            .ok_or_else(|| anyhow::anyhow!("Not a valid aural training file name: {file_name}"))
    }
}

impl AuralTrainingConfig {
    /// Returns the ID of the lesson with the given type and material.
    fn lesson_id(
        course_id: Ustr,
        material: Material,
        lesson_type: AuralTrainingLessonType,
    ) -> Ustr {
        format!("{}::{}::{}", course_id, material.folder(), lesson_type.id()).into()
    }

    /// Returns the ID of an exercise with the given short ID in the given lesson.
    fn exercise_id(lesson_id: Ustr, short_id: &str) -> Ustr {
        format!("{lesson_id}::{short_id}").into()
    }

    /// Returns the ID of the introduction lesson for the given course.
    fn introduction_lesson_id(course_id: Ustr) -> Ustr {
        format!("{course_id}::{INTRODUCTION_FOLDER}").into()
    }

    /// Returns the dependencies of a lesson. Each lesson depends on the same lesson of the courses
    /// listed in the aural training dependencies. Reading depends on imitation, dictation depends
    /// on reading, and exercises depend on the patterns lesson of the same type. Pattern imitation
    /// also depends on the introduction lesson.
    fn lesson_dependencies(
        course_id: Ustr,
        material: Material,
        lesson_type: AuralTrainingLessonType,
        aural_training_dependencies: &[Ustr],
    ) -> Vec<Ustr> {
        // Depend on the same lesson of every aural training course listed as a dependency.
        let mut dependencies = aural_training_dependencies
            .iter()
            .map(|id| Self::lesson_id(*id, material, lesson_type))
            .collect::<Vec<_>>();

        // Full exercises build on the patterns lesson of the same type.
        if material == Material::Exercises {
            dependencies.push(Self::lesson_id(course_id, Material::Patterns, lesson_type));
        }

        // The introduction is only needed explicitly by the first pattern lesson. The rest of the
        // course inherits it through the dependency chain.
        if material == Material::Patterns && lesson_type == AuralTrainingLessonType::Imitation {
            dependencies.push(Self::introduction_lesson_id(course_id));
        }

        // Each lesson type builds on the previous type, starting with imitation.
        match lesson_type {
            AuralTrainingLessonType::Imitation => {}
            AuralTrainingLessonType::Reading => {
                dependencies.push(Self::lesson_id(
                    course_id,
                    material,
                    AuralTrainingLessonType::Imitation,
                ));
            }
            AuralTrainingLessonType::Dictation => {
                dependencies.push(Self::lesson_id(
                    course_id,
                    material,
                    AuralTrainingLessonType::Reading,
                ));
            }
        }
        dependencies
    }

    /// Returns the lessons superseded by a lesson. Reading supersedes imitation, dictation
    /// supersedes reading, and exercises supersede the patterns lesson of the same type. Only
    /// lessons from the same course are included.
    fn lesson_superseded(
        course_id: Ustr,
        material: Material,
        lesson_type: AuralTrainingLessonType,
    ) -> Vec<Ustr> {
        let mut superseded = Vec::new();

        // Full exercises supersede the patterns lesson of the same type.
        if material == Material::Exercises {
            superseded.push(Self::lesson_id(course_id, Material::Patterns, lesson_type));
        }

        // Each lesson type supersedes the previous type, starting with imitation.
        match lesson_type {
            AuralTrainingLessonType::Imitation => {}
            AuralTrainingLessonType::Reading => {
                superseded.push(Self::lesson_id(
                    course_id,
                    material,
                    AuralTrainingLessonType::Imitation,
                ));
            }
            AuralTrainingLessonType::Dictation => {
                superseded.push(Self::lesson_id(
                    course_id,
                    material,
                    AuralTrainingLessonType::Reading,
                ));
            }
        }
        superseded
    }

    /// Returns the name of a lesson for the given course, material, and type.
    fn lesson_name(
        course_manifest: &CourseManifest,
        material: Material,
        lesson_type: AuralTrainingLessonType,
    ) -> String {
        format!(
            "{} - {} - {}",
            course_manifest.name,
            material.name(),
            lesson_type.name()
        )
    }

    /// Opens a required folder next to the course manifest.
    fn open_course_directory(course_root: &VfsPath, folder: &str) -> Result<VfsPath> {
        let directory = course_root
            .join(folder)
            // grcov-excl-start
            .with_context(|| format!("cannot open {folder} directory"))?;
        // grcov-excl-stop
        if !directory
            .is_dir()
            // grcov-excl-start
            .with_context(|| format!("cannot read {folder} directory {}", directory.as_str()))?
        // grcov-excl-stop
        {
            bail!(
                "{folder} directory does not exist in {}",
                course_root.as_str()
            );
        }
        Ok(directory)
    }

    /// Validates the files for an exercise and converts them into an asset. The resulting paths
    /// are relative to the course root.
    fn generate_exercise_asset(
        short_id: &str,
        folder: &str,
        files: &[AuralTrainingFile],
        lesson_type: AuralTrainingLessonType,
    ) -> Result<AuralTrainingAsset> {
        let mut audio = None;
        let mut score = None;
        let mut do_based_minor = None;
        let mut la_based_minor = None;
        let mut fixed_do = None;
        let mut takadimi = None;
        let mut target = None;
        let mut backing = None;
        for file in files {
            let path = format!("{folder}/{short_id}{}", file.suffix());
            match file {
                AuralTrainingFile::Audio(_) => audio = Some(path),
                AuralTrainingFile::Score(_) => score = Some(path),
                AuralTrainingFile::DoBasedMinor(_) => do_based_minor = Some(path),
                AuralTrainingFile::LaBasedMinor(_) => la_based_minor = Some(path),
                AuralTrainingFile::FixedDo(_) => fixed_do = Some(path),
                AuralTrainingFile::Takadimi(_) => takadimi = Some(path),
                AuralTrainingFile::Target(_) => target = Some(path),
                AuralTrainingFile::Backing(_) => backing = Some(path),
                AuralTrainingFile::IntroductionFront(_)
                | AuralTrainingFile::IntroductionBack(_)
                | AuralTrainingFile::IntroductionName(_) => {
                    bail!("Introduction file {path} cannot be used in the {folder} folder"); // grcov-excl-line
                }
            }
        }

        // Every exercise needs the audio and a clean score.
        let audio_path = audio.ok_or_else(|| {
            anyhow::anyhow!("Exercise {short_id} in {folder} is missing its audio file")
        })?;
        let score_path = score.ok_or_else(|| {
            anyhow::anyhow!("Exercise {short_id} in {folder} is missing its clean score")
        })?;

        // Rhythm and solfège exercises use different sets of answer files, so they cannot be
        // mixed in a single exercise.
        let has_solfege =
            do_based_minor.is_some() || la_based_minor.is_some() || fixed_do.is_some();
        if takadimi.is_some() && has_solfege {
            bail!(
                "Exercise {short_id} in {folder} cannot contain both takadimi and solfege scores"
            );
        }

        // Target and backing audio only make sense together. Either both are present for an
        // exercise that asks the student to perform one line, or neither is present.
        if target.is_some() != backing.is_some() {
            bail!(
                "Exercise {short_id} in {folder} must contain both target and backing audio or \
                 neither"
            );
        }

        Ok(AuralTrainingAsset {
            lesson_type,
            audio_path,
            score_path,
            do_based_minor_path: do_based_minor,
            la_based_minor_path: la_based_minor,
            fixed_do_path: fixed_do,
            takadimi_path: takadimi,
            target_path: target,
            backing_path: backing,
        })
    }

    /// Reads and groups the files in a course folder by exercise short ID. The returned file paths
    /// are relative to the course root.
    fn open_material_directory(
        course_root: &VfsPath,
        material: Material,
    ) -> Result<Vec<(String, Vec<AuralTrainingFile>)>> {
        // Collect the visible files and sort them by filename. Sorting here makes the discovered
        // short IDs and the generated exercises deterministic.
        let folder = material.folder();
        let directory = Self::open_course_directory(course_root, folder)?;
        let mut file_paths = Vec::new();
        for entry in directory
            .read_dir()
            // grcov-excl-start
            .with_context(|| format!("cannot read {folder} directory {}", directory.as_str()))?
        // grcov-excl-stop
        {
            if entry
                .is_file()
                // grcov-excl-start
                .with_context(|| format!("cannot inspect entry {}", entry.as_str()))?
                // grcov-excl-stop
                && !entry.filename().starts_with('.')
            {
                file_paths.push(entry);
            }
        }
        file_paths.sort_by_key(VfsPath::filename);

        // Group the recognized files by short ID. Keep unrecognized filenames so that a likely
        // misspelling of a sidecar file can be reported after the IDs have been discovered.
        let mut files_by_id: BTreeMap<String, Vec<AuralTrainingFile>> = BTreeMap::new();
        let mut unrecognized_files = Vec::new();
        for path in file_paths {
            let filename = path.filename();
            if let Ok(file) = AuralTrainingFile::try_from(filename.as_str()) {
                let short_id = file.short_id().to_string();
                files_by_id.entry(short_id).or_default().push(file);
            } else {
                unrecognized_files.push(filename);
            }
        }

        // Report likely misspellings of a sidecar file for an already discovered exercise.
        for filename in unrecognized_files {
            if let Some(short_id) = files_by_id
                .keys()
                .find(|short_id| filename.starts_with(&format!("{short_id}.")))
            {
                bail!("Unrecognized aural training file {filename} for exercise {short_id}");
            }
        }

        // The map is sorted by short ID, so collecting it keeps exercises in that order.
        Ok(files_by_id.into_iter().collect())
    }

    /// Generates the exercises for a lesson from the discovered exercises.
    fn generate_exercises(
        course_manifest: &CourseManifest,
        lesson_id: Ustr,
        material: Material,
        lesson_type: AuralTrainingLessonType,
        exercises: &[(String, AuralTrainingAsset)],
    ) -> Vec<ExerciseManifest> {
        let name = Self::lesson_name(course_manifest, material, lesson_type);
        exercises
            .iter()
            .map(|(short_id, asset)| ExerciseManifest {
                id: Self::exercise_id(lesson_id, short_id),
                lesson_id,
                course_id: course_manifest.id,
                name: name.clone(),
                description: None,
                exercise_type: ExerciseType::Procedural,
                exercise_asset: ExerciseAsset::AuralTrainingAsset(asset.clone()),
            })
            .collect()
    }

    /// Generates the lesson and exercise manifests for one material and lesson type.
    fn generate_lesson(
        course_manifest: &CourseManifest,
        material: Material,
        lesson_type: AuralTrainingLessonType,
        exercises: &[(String, AuralTrainingAsset)],
        aural_training_dependencies: &[Ustr],
    ) -> (LessonManifest, Vec<ExerciseManifest>) {
        // Build the lesson manifest with its dependencies and metadata.
        let lesson_id = Self::lesson_id(course_manifest.id, material, lesson_type);
        let lesson_manifest = LessonManifest {
            id: lesson_id,
            course_id: course_manifest.id,
            name: Self::lesson_name(course_manifest, material, lesson_type),
            description: None,
            dependencies: Self::lesson_dependencies(
                course_manifest.id,
                material,
                lesson_type,
                aural_training_dependencies,
            ),
            encompassed: vec![],
            superseded: Self::lesson_superseded(course_manifest.id, material, lesson_type),
            metadata: Some(BTreeMap::from([(
                "aural_training_lesson".to_string(),
                vec![format!("{}::{}", material.folder(), lesson_type.id())],
            )])),
            lesson_instructions: None,
            lesson_material: None,
        };

        // Generate one exercise for each file set discovered for this material.
        let exercises =
            Self::generate_exercises(course_manifest, lesson_id, material, lesson_type, exercises);
        (lesson_manifest, exercises)
    }

    /// Normalizes all the paths in the discovered exercises so they are relative to the library
    /// root. Generated manifests are not processed as files on disk, so this has to happen before
    /// they are returned.
    fn normalize_exercises(
        exercises: Vec<(String, AuralTrainingAsset)>,
        library_root: &VfsPath,
        course_root: &VfsPath,
    ) -> Result<Vec<(String, AuralTrainingAsset)>> {
        exercises
            .into_iter()
            .map(|(short_id, asset)| {
                let asset = asset
                    .normalize_paths(library_root, course_root)
                    // grcov-excl-start
                    .with_context(|| format!("cannot normalize paths for exercise {short_id}"))?;
                // grcov-excl-stop
                Ok((short_id, asset))
            })
            .collect()
    }

    /// Generates the introduction lesson and its flashcards from the introduction folder when it
    /// exists. The lesson is always generated, even when the folder is missing or empty, so that
    /// other courses can depend on it. The flashcards use the knowledge base file conventions for
    /// the front, optional back, and optional name. Other files, such as images referenced by the
    /// markdown, are left untouched.
    fn generate_introduction_lesson(
        course_manifest: &CourseManifest,
        course_root: &VfsPath,
        aural_training_dependencies: &[Ustr],
    ) -> Result<(LessonManifest, Vec<ExerciseManifest>)> {
        // Build the introduction lesson manifest. The lesson depends on the introduction lessons
        // of the other aural training courses.
        let lesson_id = Self::introduction_lesson_id(course_manifest.id);
        let dependencies = aural_training_dependencies
            .iter()
            .map(|id| Self::introduction_lesson_id(*id))
            .collect();
        let lesson_manifest = LessonManifest {
            id: lesson_id,
            course_id: course_manifest.id,
            name: format!("{} - Introduction", course_manifest.name),
            description: None,
            dependencies,
            encompassed: vec![],
            superseded: vec![],
            metadata: Some(BTreeMap::from([(
                "aural_training_lesson".to_string(),
                vec![INTRODUCTION_FOLDER.to_string()],
            )])),
            lesson_instructions: None,
            lesson_material: None,
        };

        // The introduction folder is optional. A missing folder simply produces an empty lesson.
        // grcov-excl-start
        let lesson_root = course_root
            .join(INTRODUCTION_FOLDER)
            .with_context(|| format!("cannot open {INTRODUCTION_FOLDER} directory"))?;
        let is_directory = lesson_root.is_dir().with_context(|| {
            format!(
                "cannot read {INTRODUCTION_FOLDER} directory {}",
                lesson_root.as_str()
            )
        })?;
        // grcov-excl-stop
        if !is_directory {
            return Ok((lesson_manifest, Vec::new()));
        }

        // Group the flashcard files by short ID. Files that are not part of the introduction
        // format are ignored.
        let mut files_by_id: BTreeMap<String, Vec<AuralTrainingFile>> = BTreeMap::new();
        for entry in lesson_root
            .read_dir()
            // grcov-excl-start
            .with_context(|| format!("cannot read {INTRODUCTION_FOLDER} directory"))?
        // grcov-excl-stop
        {
            if !entry
                .is_file()
                // grcov-excl-start
                .with_context(|| format!("cannot inspect entry {}", entry.as_str()))?
            // grcov-excl-stop
            {
                continue; // grcov-excl-line
            }
            let filename = entry.filename();
            let Ok(file) = AuralTrainingFile::try_from(filename.as_str()) else {
                continue;
            };
            if !matches!(
                file,
                AuralTrainingFile::IntroductionFront(_)
                    | AuralTrainingFile::IntroductionBack(_)
                    | AuralTrainingFile::IntroductionName(_)
            ) {
                continue;
            }
            let short_id = file.short_id().to_string();
            if short_id.is_empty() {
                bail!("Aural training file {filename} has an empty short ID");
            }
            files_by_id.entry(short_id).or_default().push(file);
        }

        // Convert each flashcard file set into an exercise that uses a standard flashcard asset.
        let library_root = course_root.root();
        let mut exercises = Vec::new();
        for (short_id, files) in files_by_id {
            // Files without a front do not produce an exercise. Only the front, back, and name
            // files are used here.
            if !files
                .iter()
                .any(|file| matches!(file, AuralTrainingFile::IntroductionFront(_)))
            {
                continue;
            }

            // The front is required. Normalize its path before placing it in the generated
            // manifest.
            let front_path = normalize_path(
                &library_root,
                course_root,
                &format!("{INTRODUCTION_FOLDER}/{short_id}{INTRODUCTION_FRONT_SUFFIX}"),
            )?;

            // The back is optional, so only add it to the exercise when its file was found.
            let back_path = if files
                .iter()
                .any(|file| matches!(file, AuralTrainingFile::IntroductionBack(_)))
            {
                Some(normalize_path(
                    &library_root,
                    course_root,
                    &format!("{INTRODUCTION_FOLDER}/{short_id}{INTRODUCTION_BACK_SUFFIX}"),
                )?)
            } else {
                None
            };

            // The name sidecar is optional and contains a JSON string.
            let name: Option<String> = if files
                .iter()
                .any(|file| matches!(file, AuralTrainingFile::IntroductionName(_)))
            {
                let path = lesson_root.join(format!("{short_id}{INTRODUCTION_NAME_SUFFIX}"))?;
                let content = path
                    .read_to_string()
                    // grcov-excl-start
                    .with_context(|| {
                        format!("cannot open aural training name file {}", path.as_str())
                    })?;
                // grcov-excl-stop
                Some(serde_json::from_str(&content).with_context(|| {
                    format!("cannot parse aural training name file {}", path.as_str())
                })?)
            } else {
                None
            };

            exercises.push(ExerciseManifest {
                id: Self::exercise_id(lesson_id, &short_id),
                lesson_id,
                course_id: course_manifest.id,
                name: name.unwrap_or(format!("Exercise {short_id}")),
                description: None,
                exercise_type: ExerciseType::Procedural,
                exercise_asset: ExerciseAsset::FlashcardAsset {
                    front_path,
                    back_path,
                },
            });
        }

        Ok((lesson_manifest, exercises))
    }

    /// Generates the six practical lessons and their exercises for the course.
    fn generate_lessons(
        course_manifest: &CourseManifest,
        patterns: &[(String, Vec<AuralTrainingFile>)],
        exercises: &[(String, Vec<AuralTrainingFile>)],
        course_root: &VfsPath,
        aural_training_dependencies: &[Ustr],
    ) -> Result<Vec<(LessonManifest, Vec<ExerciseManifest>)>> {
        // Generate the lessons for both material folders in the order students progress through
        // them. Each lesson is generated even when its folder is empty.
        let library_root = course_root.root();
        let mut lessons = Vec::new();
        for (material, lesson_type) in [
            (Material::Patterns, AuralTrainingLessonType::Imitation),
            (Material::Patterns, AuralTrainingLessonType::Reading),
            (Material::Patterns, AuralTrainingLessonType::Dictation),
            (Material::Exercises, AuralTrainingLessonType::Imitation),
            (Material::Exercises, AuralTrainingLessonType::Reading),
            (Material::Exercises, AuralTrainingLessonType::Dictation),
        ] {
            let files = match material {
                Material::Patterns => patterns,
                Material::Exercises => exercises,
            };
            let exercises = files
                .iter()
                .map(|(short_id, files)| {
                    let asset = Self::generate_exercise_asset(
                        short_id,
                        material.folder(),
                        files,
                        lesson_type,
                    )?;
                    Ok((short_id.clone(), asset))
                })
                .collect::<Result<Vec<_>>>()?;
            let exercises = Self::normalize_exercises(exercises, &library_root, course_root)?;
            lessons.push(Self::generate_lesson(
                course_manifest,
                material,
                lesson_type,
                &exercises,
                aural_training_dependencies,
            ));
        }
        Ok(lessons)
    }

    /// Returns the course metadata with the aural training marker added.
    fn generate_course_metadata(
        metadata: Option<&BTreeMap<String, Vec<String>>>,
    ) -> BTreeMap<String, Vec<String>> {
        let mut metadata = metadata.cloned().unwrap_or_default();
        metadata.insert(
            "aural_training_course".to_string(),
            vec!["true".to_string()],
        );
        metadata
    }
}

impl GenerateManifests for AuralTrainingConfig {
    fn generate_manifests(
        &self,
        course_root: &VfsPath,
        course_manifest: &CourseManifest,
        _preferences: &UserPreferences,
    ) -> Result<GeneratedCourse> {
        // Generate the introduction lesson from its flashcards when the optional folder exists.
        // The lesson is always generated so that other courses can depend on it.
        let introduction = Self::generate_introduction_lesson(
            course_manifest,
            course_root,
            &self.aural_training_dependencies,
        )?;

        // Read and group the files in both material folders once.
        let patterns = Self::open_material_directory(course_root, Material::Patterns)?;
        let exercises = Self::open_material_directory(course_root, Material::Exercises)?;

        // Generate all the practical lessons. Lessons are generated even when a folder is empty so
        // that the dependencies between lessons remain intact as the course is being built.
        let mut lessons = vec![introduction];
        lessons.extend(Self::generate_lessons(
            course_manifest,
            &patterns,
            &exercises,
            course_root,
            &self.aural_training_dependencies,
        )?);

        // Preserve the author's metadata while adding the course marker.
        let metadata = Self::generate_course_metadata(course_manifest.metadata.as_ref());

        Ok(GeneratedCourse {
            lessons,
            updated_metadata: Some(metadata),
            updated_instructions: None,
        })
    }
}

#[cfg(test)]
#[cfg_attr(coverage, coverage(off))]
mod test {
    use anyhow::Result;
    use std::{collections::HashSet, fs, path::Path};

    use crate::data::{BasicAsset, CourseGenerator, VerifyPaths};

    use super::*;

    /// Returns the root of a virtual filesystem backed by the given temporary directory.
    fn vfs_path(path: &Path) -> VfsPath {
        VfsPath::new(vfs::PhysicalFS::new(path))
    }

    /// Creates a temporary library and course with the given files. The introduction and material
    /// folders exist even if they are empty.
    fn setup(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, VfsPath)> {
        let temp_dir = tempfile::tempdir()?;
        let course_path = temp_dir.path().join("course");
        fs::create_dir_all(course_path.join("introduction"))?;
        fs::create_dir_all(course_path.join("patterns"))?;
        fs::create_dir_all(course_path.join("exercises"))?;
        for (relative_path, contents) in files {
            let path = course_path.join(relative_path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, contents)?;
        }
        let course_root = vfs_path(temp_dir.path()).join("course")?;
        Ok((temp_dir, course_root))
    }

    /// Returns a course manifest configured to use the aural training generator.
    fn course_manifest() -> CourseManifest {
        CourseManifest {
            id: "course".into(),
            name: "Course".into(),
            dependencies: vec![],
            encompassed: vec![],
            superseded: vec![],
            description: None,
            authors: None,
            metadata: None,
            course_material: None,
            course_instructions: None,
            generator_config: Some(CourseGenerator::AuralTraining(
                AuralTrainingConfig::default(),
            )),
        }
    }

    /// Generates a course from a temporary directory containing the given files.
    fn generate(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, GeneratedCourse)> {
        let (temp_dir, course_root) = setup(files)?;
        let generated = CourseGenerator::AuralTraining(AuralTrainingConfig::default())
            .generate_manifests(
                &course_root,
                &course_manifest(),
                &UserPreferences::default(),
            )?;
        Ok((temp_dir, generated))
    }

    /// Returns the error produced while generating a course from the given files.
    fn generation_error(files: &[(&str, &str)]) -> Result<String> {
        let (_temp_dir, course_root) = setup(files)?;
        let error = CourseGenerator::AuralTraining(AuralTrainingConfig::default())
            .generate_manifests(
                &course_root,
                &course_manifest(),
                &UserPreferences::default(),
            )
            .unwrap_err();
        Ok(error.to_string())
    }

    /// Returns the lesson with the given ID from the generated course.
    fn get_lesson<'a>(course: &'a GeneratedCourse, id: &str) -> &'a LessonManifest {
        course
            .lessons
            .iter()
            .find(|(lesson, _)| lesson.id == id)
            .map(|(lesson, _)| lesson)
            .unwrap()
    }

    /// Returns the exercises in the lesson with the given ID.
    fn lesson_exercises<'a>(course: &'a GeneratedCourse, id: &str) -> &'a [ExerciseManifest] {
        course
            .lessons
            .iter()
            .find(|(lesson, _)| lesson.id == id)
            .map(|(_, exercises)| exercises.as_slice())
            .unwrap()
    }

    /// Verifies the IDs generated for lessons and exercises.
    #[test]
    fn lesson_and_exercise_ids() {
        let course_id = Ustr::from("course");
        assert_eq!(
            AuralTrainingConfig::lesson_id(
                course_id,
                Material::Patterns,
                AuralTrainingLessonType::Imitation,
            ),
            Ustr::from("course::patterns::imitation")
        );
        assert_eq!(
            AuralTrainingConfig::lesson_id(
                course_id,
                Material::Exercises,
                AuralTrainingLessonType::Dictation,
            ),
            Ustr::from("course::exercises::dictation")
        );

        let lesson_id = Ustr::from("course::patterns::reading");
        assert_eq!(
            AuralTrainingConfig::exercise_id(lesson_id, "ex1"),
            Ustr::from("course::patterns::reading::ex1")
        );
    }

    /// Verifies that filenames are converted to the right file variant with their short ID.
    #[test]
    fn parses_filenames() {
        assert_eq!(
            AuralTrainingFile::try_from("ex1.mp3").ok(),
            Some(AuralTrainingFile::Audio("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.png").ok(),
            Some(AuralTrainingFile::Score("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.do-based-minor.png").ok(),
            Some(AuralTrainingFile::DoBasedMinor("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.la-based-minor.png").ok(),
            Some(AuralTrainingFile::LaBasedMinor("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.fixed-do.png").ok(),
            Some(AuralTrainingFile::FixedDo("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.takadimi.png").ok(),
            Some(AuralTrainingFile::Takadimi("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.target.mp3").ok(),
            Some(AuralTrainingFile::Target("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.backing.mp3").ok(),
            Some(AuralTrainingFile::Backing("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.front.md").ok(),
            Some(AuralTrainingFile::IntroductionFront("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.back.md").ok(),
            Some(AuralTrainingFile::IntroductionBack("ex1".to_string()))
        );
        assert_eq!(
            AuralTrainingFile::try_from("ex1.name.json").ok(),
            Some(AuralTrainingFile::IntroductionName("ex1".to_string()))
        );

        // Dots in the short ID do not interfere with recognizing the file kind.
        assert_eq!(
            AuralTrainingFile::try_from("a.b.c.target.mp3").ok(),
            Some(AuralTrainingFile::Target("a.b.c".to_string()))
        );
        assert!(AuralTrainingFile::try_from("ex1.wav").is_err());
    }

    /// Verifies that all files are grouped, normalized, and included in the generated lessons.
    #[test]
    fn generates_assets_and_lessons() -> Result<()> {
        let files = [
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/ex1.do-based-minor.png", "do"),
            ("patterns/ex1.la-based-minor.png", "la"),
            ("patterns/ex1.fixed-do.png", "fixed"),
            ("patterns/ex1.target.mp3", "target"),
            ("patterns/ex1.backing.mp3", "backing"),
            ("exercises/ex2.mp3", "audio"),
            ("exercises/ex2.png", "score"),
            ("exercises/ex2.takadimi.png", "takadimi"),
        ];
        let (temp_dir, generated) = generate(&files)?;

        // The introduction is followed by the pattern and exercise lessons for each type.
        assert_eq!(generated.lessons.len(), 7);
        assert_eq!(
            generated
                .lessons
                .iter()
                .map(|(lesson, _)| lesson.id)
                .collect::<Vec<_>>(),
            vec![
                Ustr::from("course::introduction"),
                Ustr::from("course::patterns::imitation"),
                Ustr::from("course::patterns::reading"),
                Ustr::from("course::patterns::dictation"),
                Ustr::from("course::exercises::imitation"),
                Ustr::from("course::exercises::reading"),
                Ustr::from("course::exercises::dictation"),
            ]
        );

        // Every pattern lesson uses the one pattern, and every exercise lesson uses the one full
        // exercise.
        for (lesson_type, lesson_type_id) in [
            (AuralTrainingLessonType::Imitation, "imitation"),
            (AuralTrainingLessonType::Reading, "reading"),
            (AuralTrainingLessonType::Dictation, "dictation"),
        ] {
            let pattern_lesson_id = format!("course::patterns::{lesson_type_id}");
            let exercises = lesson_exercises(&generated, &pattern_lesson_id);
            assert_eq!(exercises.len(), 1);
            assert_eq!(
                exercises[0].id,
                Ustr::from(&format!("{pattern_lesson_id}::ex1"))
            );
            let ExerciseAsset::AuralTrainingAsset(asset) = &exercises[0].exercise_asset else {
                panic!("expected an aural training asset");
            };
            assert_eq!(asset.lesson_type, lesson_type);

            let exercise_lesson_id = format!("course::exercises::{lesson_type_id}");
            let exercises = lesson_exercises(&generated, &exercise_lesson_id);
            assert_eq!(exercises.len(), 1);
            assert_eq!(
                exercises[0].id,
                Ustr::from(&format!("{exercise_lesson_id}::ex2"))
            );
            let ExerciseAsset::AuralTrainingAsset(asset) = &exercises[0].exercise_asset else {
                panic!("expected an aural training asset");
            };
            assert_eq!(asset.lesson_type, lesson_type);
        }

        // Verify the optional paths of the solfège pattern and the paths of the rhythm exercise.
        let ExerciseAsset::AuralTrainingAsset(ex1) =
            &lesson_exercises(&generated, "course::patterns::imitation")[0].exercise_asset
        else {
            panic!("expected an aural training asset");
        };
        assert_eq!(ex1.audio_path, "course/patterns/ex1.mp3");
        assert_eq!(ex1.score_path, "course/patterns/ex1.png");
        assert_eq!(
            ex1.do_based_minor_path.as_deref(),
            Some("course/patterns/ex1.do-based-minor.png")
        );
        assert_eq!(
            ex1.la_based_minor_path.as_deref(),
            Some("course/patterns/ex1.la-based-minor.png")
        );
        assert_eq!(
            ex1.fixed_do_path.as_deref(),
            Some("course/patterns/ex1.fixed-do.png")
        );
        assert_eq!(ex1.takadimi_path, None);
        assert_eq!(
            ex1.target_path.as_deref(),
            Some("course/patterns/ex1.target.mp3")
        );
        assert_eq!(
            ex1.backing_path.as_deref(),
            Some("course/patterns/ex1.backing.mp3")
        );
        assert!(ex1.verify_paths(&vfs_path(temp_dir.path()))?);
        let ExerciseAsset::AuralTrainingAsset(ex2) =
            &lesson_exercises(&generated, "course::exercises::dictation")[0].exercise_asset
        else {
            panic!("expected an aural training asset");
        };
        assert_eq!(ex2.audio_path, "course/exercises/ex2.mp3");
        assert_eq!(ex2.score_path, "course/exercises/ex2.png");
        assert_eq!(
            ex2.takadimi_path.as_deref(),
            Some("course/exercises/ex2.takadimi.png")
        );
        assert_eq!(ex2.do_based_minor_path, None);
        assert_eq!(ex2.la_based_minor_path, None);
        assert_eq!(ex2.fixed_do_path, None);
        assert_eq!(ex2.target_path, None);
        assert_eq!(ex2.backing_path, None);
        assert!(ex2.verify_paths(&vfs_path(temp_dir.path()))?);

        // Verify the course and lesson metadata. The generator does not add prose descriptions or
        // instructions.
        assert_eq!(
            generated.updated_metadata.as_ref().unwrap()["aural_training_course"],
            vec!["true"]
        );
        assert!(generated.updated_instructions.is_none());
        let lesson = get_lesson(&generated, "course::patterns::reading");
        assert_eq!(
            lesson.metadata.as_ref().unwrap()["aural_training_lesson"],
            vec!["patterns::reading"]
        );
        assert_eq!(lesson.description, None);
        assert_eq!(lesson.lesson_instructions, None);
        Ok(())
    }

    /// Verifies introduction flashcards use the front, back, and name files while ignoring other
    /// assets and sidecars.
    #[test]
    fn generates_introduction_flashcards() -> Result<()> {
        let files = [
            (
                "introduction/ex1.front.md",
                "# Notation\n![Diagram](diagram.png)",
            ),
            ("introduction/ex1.back.md", "A note and its value"),
            ("introduction/ex1.name.json", "\"Notation card\""),
            (
                "introduction/ex1.description.json",
                "\"Ignored description\"",
            ),
            ("introduction/ex1.type.json", "\"Declarative\""),
            ("introduction/ex2.front.md", "A front without a back"),
            ("introduction/diagram.png", "image contents"),
            ("introduction/ex3.back.md", "back without a front"),
            ("introduction/ex3.name.json", "\"Ignored name\""),
        ];
        let (temp_dir, generated) = generate(&files)?;

        // Only the two flashcards with fronts are generated.
        let introduction = lesson_exercises(&generated, "course::introduction");
        assert_eq!(introduction.len(), 2);
        assert_eq!(
            introduction
                .iter()
                .map(|exercise| exercise.id)
                .collect::<Vec<_>>(),
            vec![
                Ustr::from("course::introduction::ex1"),
                Ustr::from("course::introduction::ex2"),
            ]
        );

        // The first card uses its name file, but the description and type files are ignored.
        let first = &introduction[0];
        assert_eq!(first.name, "Notation card");
        assert_eq!(first.description, None);
        assert_eq!(first.exercise_type, ExerciseType::Procedural);
        let ExerciseAsset::FlashcardAsset {
            front_path,
            back_path,
        } = &first.exercise_asset
        else {
            panic!("expected a flashcard asset");
        };
        assert_eq!(front_path, "course/introduction/ex1.front.md");
        assert_eq!(
            back_path.as_deref(),
            Some("course/introduction/ex1.back.md")
        );
        assert!(
            first
                .exercise_asset
                .verify_paths(&vfs_path(temp_dir.path()))?
        );

        // A missing back is allowed, and a missing name uses the knowledge base default.
        let second = &introduction[1];
        assert_eq!(second.name, "Exercise ex2");
        let ExerciseAsset::FlashcardAsset {
            front_path,
            back_path,
        } = &second.exercise_asset
        else {
            panic!("expected a flashcard asset");
        };
        assert_eq!(front_path, "course/introduction/ex2.front.md");
        assert!(back_path.is_none());

        // Other files are left in place and are not represented in the exercise.
        assert_eq!(
            fs::read_to_string(temp_dir.path().join("course/introduction/diagram.png"))?,
            "image contents"
        );
        let lesson = get_lesson(&generated, "course::introduction");
        assert_eq!(lesson.name, "Course - Introduction");
        assert_eq!(lesson.description, None);
        assert_eq!(
            lesson.metadata.as_ref().unwrap()["aural_training_lesson"],
            vec!["introduction"]
        );
        assert_eq!(lesson.lesson_instructions, None);
        Ok(())
    }

    /// Verifies that malformed flashcard name files fail course generation.
    #[test]
    fn reports_malformed_introduction_names() -> Result<()> {
        let error = generation_error(&[
            ("introduction/ex1.front.md", "Front"),
            ("introduction/ex1.name.json", "not json"),
        ])?;
        assert!(error.contains("ex1.name.json") && error.contains("cannot parse"));
        Ok(())
    }

    /// Verifies that an introduction file with an empty short ID is an error.
    #[test]
    fn reports_empty_introduction_short_id() -> Result<()> {
        let error = generation_error(&[("introduction/.front.md", "Front")])?;
        assert!(error.contains(".front.md") && error.contains("empty short ID"));
        Ok(())
    }

    /// Verifies the dependencies of all seven lessons.
    #[test]
    fn lesson_dependencies() -> Result<()> {
        let (_temp_dir, generated) = generate(&[
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("exercises/ex2.mp3", "audio"),
            ("exercises/ex2.png", "score"),
        ])?;

        // The introduction has no prerequisites and is a prerequisite only for pattern imitation.
        assert!(
            get_lesson(&generated, "course::introduction")
                .dependencies
                .is_empty()
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::imitation").dependencies,
            vec![Ustr::from("course::introduction")]
        );

        // The lesson types build on each other in both material folders.
        assert_eq!(
            get_lesson(&generated, "course::patterns::reading").dependencies,
            vec![Ustr::from("course::patterns::imitation")]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::dictation").dependencies,
            vec![Ustr::from("course::patterns::reading")]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::imitation").dependencies,
            vec![Ustr::from("course::patterns::imitation")]
        );

        // Exercise lessons also depend on the pattern lesson of the same type.
        assert_eq!(
            get_lesson(&generated, "course::exercises::reading").dependencies,
            vec![
                Ustr::from("course::patterns::reading"),
                Ustr::from("course::exercises::imitation")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::dictation").dependencies,
            vec![
                Ustr::from("course::patterns::dictation"),
                Ustr::from("course::exercises::reading")
            ]
        );

        // Verify the superseded lessons within the course.
        assert!(
            get_lesson(&generated, "course::introduction")
                .superseded
                .is_empty()
        );
        assert!(
            get_lesson(&generated, "course::patterns::imitation")
                .superseded
                .is_empty()
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::reading").superseded,
            vec![Ustr::from("course::patterns::imitation")]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::dictation").superseded,
            vec![Ustr::from("course::patterns::reading")]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::imitation").superseded,
            vec![Ustr::from("course::patterns::imitation")]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::reading").superseded,
            vec![
                Ustr::from("course::patterns::reading"),
                Ustr::from("course::exercises::imitation")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::dictation").superseded,
            vec![
                Ustr::from("course::patterns::dictation"),
                Ustr::from("course::exercises::reading")
            ]
        );
        assert!(
            generated
                .lessons
                .iter()
                .all(|(lesson, _)| lesson.encompassed.is_empty())
        );
        Ok(())
    }

    /// Verifies that aural training dependencies link the corresponding lessons in another course.
    #[test]
    fn lesson_dependencies_with_aural_training_dependencies() -> Result<()> {
        let config = AuralTrainingConfig {
            aural_training_dependencies: vec!["dependency_course".into()],
            ..Default::default()
        };
        let (_temp_dir, course_root) = setup(&[])?;
        let generated = config.generate_manifests(
            &course_root,
            &course_manifest(),
            &UserPreferences::default(),
        )?;
        assert_eq!(generated.lessons.len(), 7);
        assert_eq!(
            get_lesson(&generated, "course::introduction").dependencies,
            vec![Ustr::from("dependency_course::introduction")]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::imitation").dependencies,
            vec![
                Ustr::from("dependency_course::patterns::imitation"),
                Ustr::from("course::introduction")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::reading").dependencies,
            vec![
                Ustr::from("dependency_course::patterns::reading"),
                Ustr::from("course::patterns::imitation")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::dictation").dependencies,
            vec![
                Ustr::from("dependency_course::patterns::dictation"),
                Ustr::from("course::patterns::reading")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::imitation").dependencies,
            vec![
                Ustr::from("dependency_course::exercises::imitation"),
                Ustr::from("course::patterns::imitation")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::reading").dependencies,
            vec![
                Ustr::from("dependency_course::exercises::reading"),
                Ustr::from("course::patterns::reading"),
                Ustr::from("course::exercises::imitation")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::dictation").dependencies,
            vec![
                Ustr::from("dependency_course::exercises::dictation"),
                Ustr::from("course::patterns::dictation"),
                Ustr::from("course::exercises::reading")
            ]
        );

        // Dependencies from other courses do not become superseded lessons. Only lessons from the
        // same course are superseded.
        assert!(
            get_lesson(&generated, "course::introduction")
                .superseded
                .is_empty()
        );
        assert!(
            get_lesson(&generated, "course::patterns::imitation")
                .superseded
                .is_empty()
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::reading").superseded,
            vec![Ustr::from("course::patterns::imitation")]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::dictation").superseded,
            vec![Ustr::from("course::patterns::reading")]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::imitation").superseded,
            vec![Ustr::from("course::patterns::imitation")]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::reading").superseded,
            vec![
                Ustr::from("course::patterns::reading"),
                Ustr::from("course::exercises::imitation")
            ]
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::dictation").superseded,
            vec![
                Ustr::from("course::patterns::dictation"),
                Ustr::from("course::exercises::reading")
            ]
        );
        assert!(
            generated
                .lessons
                .iter()
                .all(|(lesson, _)| lesson.encompassed.is_empty())
        );
        Ok(())
    }

    /// Verifies that aural training dependencies link the corresponding lessons in two courses.
    #[test]
    fn generate_manifests_with_aural_training_dependencies() -> Result<()> {
        let course1_config = AuralTrainingConfig::default();
        let course2_config = AuralTrainingConfig {
            aural_training_dependencies: vec!["course1".into()],
            ..Default::default()
        };
        let build_manifest = |id: &str, config: &AuralTrainingConfig| CourseManifest {
            id: id.into(),
            name: id.into(),
            dependencies: vec![],
            encompassed: vec![],
            superseded: vec![],
            description: None,
            authors: None,
            metadata: None,
            course_material: None,
            course_instructions: None,
            generator_config: Some(CourseGenerator::AuralTraining(config.clone())),
        };
        let temp_dir = tempfile::tempdir()?;
        for course in ["course1", "course2"] {
            fs::create_dir_all(temp_dir.path().join(course).join("patterns"))?;
            fs::create_dir_all(temp_dir.path().join(course).join("exercises"))?;
        }
        let library_root = vfs_path(temp_dir.path());
        let generated_course1 = course1_config.generate_manifests(
            &library_root.join("course1")?,
            &build_manifest("course1", &course1_config),
            &UserPreferences::default(),
        )?;
        let generated_course2 = course2_config.generate_manifests(
            &library_root.join("course2")?,
            &build_manifest("course2", &course2_config),
            &UserPreferences::default(),
        )?;

        assert!(
            get_lesson(&generated_course1, "course1::introduction")
                .dependencies
                .is_empty()
        );
        assert_eq!(
            get_lesson(&generated_course1, "course1::patterns::imitation").dependencies,
            vec![Ustr::from("course1::introduction")]
        );
        assert_eq!(
            get_lesson(&generated_course1, "course1::exercises::dictation").dependencies,
            vec![
                Ustr::from("course1::patterns::dictation"),
                Ustr::from("course1::exercises::reading")
            ]
        );
        assert_eq!(
            get_lesson(&generated_course2, "course2::introduction").dependencies,
            vec![Ustr::from("course1::introduction")]
        );
        assert_eq!(
            get_lesson(&generated_course2, "course2::patterns::imitation").dependencies,
            vec![
                Ustr::from("course1::patterns::imitation"),
                Ustr::from("course2::introduction")
            ]
        );
        assert_eq!(
            get_lesson(&generated_course2, "course2::exercises::dictation").dependencies,
            vec![
                Ustr::from("course1::exercises::dictation"),
                Ustr::from("course2::patterns::dictation"),
                Ustr::from("course2::exercises::reading")
            ]
        );

        let courses = [&generated_course1, &generated_course2];
        let lesson_ids = courses
            .iter()
            .flat_map(|course| course.lessons.iter().map(|(lesson, _)| lesson.id))
            .collect::<HashSet<_>>();
        assert_eq!(lesson_ids.len(), 14);
        for course in courses {
            for (lesson, _) in &course.lessons {
                for dependency in &lesson.dependencies {
                    assert!(
                        lesson_ids.contains(dependency),
                        "dependency {dependency} for lesson {} was not generated",
                        lesson.id
                    );
                }
            }
        }
        Ok(())
    }

    /// Verifies that exercises are returned in short ID order.
    #[test]
    fn sorts_exercises_by_short_id() -> Result<()> {
        let (_temp_dir, generated) = generate(&[
            ("patterns/ex3.mp3", "audio"),
            ("patterns/ex3.png", "score"),
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/ex2.mp3", "audio"),
            ("patterns/ex2.png", "score"),
        ])?;
        let ids = lesson_exercises(&generated, "course::patterns::imitation")
            .iter()
            .map(|exercise| exercise.id)
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            vec![
                Ustr::from("course::patterns::imitation::ex1"),
                Ustr::from("course::patterns::imitation::ex2"),
                Ustr::from("course::patterns::imitation::ex3"),
            ]
        );
        Ok(())
    }

    /// Verifies that files unrelated to the aural training exercises are ignored.
    #[test]
    fn ignores_hidden_unrelated_and_nested_files() -> Result<()> {
        let (_temp_dir, generated) = generate(&[
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/.DS_Store", "hidden"),
            ("patterns/README.md", "unrelated"),
            ("patterns/nested/ignored.mp3", "audio"),
            ("exercises/.DS_Store", "hidden"),
        ])?;
        assert_eq!(
            lesson_exercises(&generated, "course::patterns::imitation").len(),
            1
        );
        assert!(lesson_exercises(&generated, "course::exercises::imitation").is_empty());
        Ok(())
    }

    /// Verifies that missing required directories and files fail with useful errors.
    #[test]
    fn reports_missing_folders_and_files() -> Result<()> {
        let (temp_dir, course_root) = setup(&[])?;

        // The practical material folders are required.
        fs::remove_dir(temp_dir.path().join("course/patterns"))?;
        let error = CourseGenerator::AuralTraining(AuralTrainingConfig::default())
            .generate_manifests(
                &course_root,
                &course_manifest(),
                &UserPreferences::default(),
            )
            .unwrap_err();
        assert!(error.to_string().contains("patterns directory"));

        // Each exercise requires both its audio and its clean score.
        let error = generation_error(&[("patterns/ex1.mp3", "audio")])?;
        assert!(error.contains("ex1") && error.contains("clean score"));
        let error = generation_error(&[("patterns/ex1.png", "score")])?;
        assert!(error.contains("ex1") && error.contains("audio"));
        let error = generation_error(&[("patterns/ex1.takadimi.png", "rhythm")])?;
        assert!(error.contains("ex1") && error.contains("audio"));
        Ok(())
    }

    /// Verifies that a course without an introduction folder still has an empty introduction
    /// lesson that other lessons can depend on.
    #[test]
    fn missing_introduction_is_allowed() -> Result<()> {
        let (temp_dir, course_root) = setup(&[])?;
        fs::remove_dir(temp_dir.path().join("course/introduction"))?;
        let generated = CourseGenerator::AuralTraining(AuralTrainingConfig::default())
            .generate_manifests(
                &course_root,
                &course_manifest(),
                &UserPreferences::default(),
            )?;
        assert_eq!(generated.lessons.len(), 7);
        assert!(lesson_exercises(&generated, "course::introduction").is_empty());
        assert!(
            get_lesson(&generated, "course::introduction")
                .dependencies
                .is_empty()
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::imitation").dependencies,
            vec![Ustr::from("course::introduction")]
        );
        assert_eq!(
            get_lesson(&generated, "course::patterns::reading").dependencies,
            vec![Ustr::from("course::patterns::imitation")]
        );
        Ok(())
    }

    /// Verifies that malformed sidecar files are reported instead of being ignored.
    #[test]
    fn reports_unrecognized_sidecars() -> Result<()> {
        let error = generation_error(&[
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/ex1.fixeddo.png", "misspelled fixed-do"),
        ])?;
        // The misspelled file is interpreted as a clean score for a different short ID. That
        // exercise is missing its audio, so the mistake still stops course generation.
        assert!(error.contains("ex1.fixeddo") && error.contains("audio"));

        let error = generation_error(&[
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/ex1.notes", "unrecognized sidecar"),
        ])?;
        assert!(error.contains("ex1.notes") && error.contains("Unrecognized"));
        Ok(())
    }

    /// Verifies that takadimi and solfège scores cannot be mixed in one exercise.
    #[test]
    fn rejects_mixed_takadimi_and_solfege() -> Result<()> {
        for solfege_file in [
            "patterns/ex1.do-based-minor.png",
            "patterns/ex1.la-based-minor.png",
            "patterns/ex1.fixed-do.png",
        ] {
            let error = generation_error(&[
                ("patterns/ex1.mp3", "audio"),
                ("patterns/ex1.png", "score"),
                ("patterns/ex1.takadimi.png", "rhythm"),
                (solfege_file, "solfege"),
            ])?;
            assert!(
                error.contains("takadimi") && error.contains("solfege"),
                "unexpected error: {error}"
            );
        }
        Ok(())
    }

    /// Verifies that target and backing audio must be supplied together.
    #[test]
    fn rejects_unpaired_target_and_backing_audio() -> Result<()> {
        // Target audio without backing audio is invalid.
        let error = generation_error(&[
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/ex1.target.mp3", "target"),
        ])?;
        assert!(error.contains("target") && error.contains("backing"));

        // Backing audio without target audio is invalid too.
        let error = generation_error(&[
            ("patterns/ex1.mp3", "audio"),
            ("patterns/ex1.png", "score"),
            ("patterns/ex1.backing.mp3", "backing"),
        ])?;
        assert!(error.contains("target") && error.contains("backing"));
        Ok(())
    }

    /// Verifies that empty material folders still produce all lessons and dependencies.
    #[test]
    fn empty_folders_produce_empty_lessons() -> Result<()> {
        let (_temp_dir, generated) = generate(&[])?;
        assert_eq!(generated.lessons.len(), 7);
        assert!(
            generated
                .lessons
                .iter()
                .all(|(_, exercises)| exercises.is_empty())
        );
        assert_eq!(
            get_lesson(&generated, "course::exercises::dictation").dependencies,
            vec![
                Ustr::from("course::patterns::dictation"),
                Ustr::from("course::exercises::reading")
            ]
        );
        Ok(())
    }

    /// Verifies that existing metadata and instructions are preserved.
    #[test]
    fn preserves_existing_course_metadata_and_instructions() -> Result<()> {
        let (temp_dir, course_root) = setup(&[])?;
        let mut manifest = course_manifest();
        manifest.metadata = Some(BTreeMap::from([(
            "custom".to_string(),
            vec!["value".to_string()],
        )]));
        manifest.course_instructions = Some(BasicAsset::InlinedAsset {
            content: "custom".to_string(),
            original_path: None,
        });
        let generated = CourseGenerator::AuralTraining(AuralTrainingConfig::default())
            .generate_manifests(&course_root, &manifest, &UserPreferences::default())?;
        let metadata = generated.updated_metadata.unwrap();
        assert_eq!(metadata["custom"], vec!["value"]);
        assert_eq!(metadata["aural_training_course"], vec!["true"]);
        assert!(generated.updated_instructions.is_none());
        drop(temp_dir);
        Ok(())
    }
}
