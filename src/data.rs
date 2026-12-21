//! Defines the basic data structures used by Trane to describe courses, lessons, and exercises,
//! store the results of a student's attempt at mastering an exercise, the options avaialble to
//! control the behavior of the scheduler, among other things.

pub mod course_generator;
pub mod filter;

use anyhow::{Result, bail, ensure};
use derive_builder::Builder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ustr::Ustr;
use vfs::VfsPath;

use crate::data::course_generator::{
    aural_training::{AuralTrainingConfig, AuralTrainingLessonType},
    knowledge_base::KnowledgeBaseConfig,
    literacy::{LiteracyConfig, LiteracyLessonType},
    transcription::{TranscriptionConfig, TranscriptionLink, TranscriptionPreferences},
};

/// The score used by students to evaluate their mastery of a particular exercise after a trial.
/// More detailed descriptions of the levels are provided using the example of an exercise that
/// requires the student to learn a musical passage.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum MasteryScore {
    /// One signifies the student has barely any mastery of the exercise. For a musical passage,
    /// this level of mastery represents the initial attempts at hearing and reading the music, and
    /// figuring out the movements required to perform it.
    One,

    /// Two signifies the student has achieved some mastery of the exercise. For a musical passage,
    /// this level of mastery represents the stage at which the student knows the music, the
    /// required movements, and can perform the passage slowly with some mistakes.
    Two,

    /// Three signifies the student has achieved significant mastery of the exercise. For a musical
    /// passage, this level of mastery represents the stage at which the student can perform the
    /// material slowly with barely any mistakes, and has begun to learn it at higher tempos.
    Three,

    /// Four signifies the student has gained mastery of the exercise, requiring almost not
    /// conscious thought to complete it. For a musical passage, this level of mastery represents
    /// the stage at which the student can perform the material at the desired tempo with all
    /// elements (rhythm, dynamics, etc.) completely integrated into the performance.
    Four,

    /// Five signifies the student has gained total mastery of the material and can apply it in
    /// novel situations and come up with new variations. For exercises that test declarative
    /// knowledge or that do not easily lend themselves for variations (e.g., a question on some
    /// programming language's feature), the difference between the fourth and fifth level is just a
    /// matter of increased speed and accuracy. For a musical passage, this level of mastery
    /// represents the stage at which the student can perform the material without making mistakes.
    /// In addition, they can also play their own variations of the material by modifying the
    /// melody, harmony, dynamics, rhythm, etc., and do so effortlessly.
    Five,
}

impl MasteryScore {
    /// Assigns a float value to each of the values of `MasteryScore`.
    #[must_use]
    pub fn float_score(&self) -> f32 {
        match *self {
            Self::One => 1.0,
            Self::Two => 2.0,
            Self::Three => 3.0,
            Self::Four => 4.0,
            Self::Five => 5.0,
        }
    }
}

impl TryFrom<MasteryScore> for f32 {
    type Error = ();

    fn try_from(score: MasteryScore) -> Result<f32, ()> {
        Ok(score.float_score())
    }
}

impl TryFrom<f32> for MasteryScore {
    type Error = ();

    fn try_from(score: f32) -> Result<MasteryScore, ()> {
        if (score - 1.0_f32).abs() < f32::EPSILON {
            Ok(MasteryScore::One)
        } else if (score - 2.0_f32).abs() < f32::EPSILON {
            Ok(MasteryScore::Two)
        } else if (score - 3.0_f32).abs() < f32::EPSILON {
            Ok(MasteryScore::Three)
        } else if (score - 4.0_f32).abs() < f32::EPSILON {
            Ok(MasteryScore::Four)
        } else if (score - 5.0_f32).abs() < f32::EPSILON {
            Ok(MasteryScore::Five)
        } else {
            Err(())
        }
    }
}

//@<lp-example-4
/// The result of a single trial.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct ExerciseTrial {
    /// The ID of the exercise to which the trial belongs.
    pub exercise_id: Ustr,

    /// The score assigned to the exercise after the trial.
    pub score: f32,

    /// The timestamp at which the trial happened.
    pub timestamp: i64,
}
//>@lp-example-4

/// The delta between the predicted and actual score for a single exercise trial.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct ExerciseDelta {
    /// The ID of the exercise to which the delta belongs.
    pub exercise_id: Ustr,

    /// The delta between the predicted and actual score.
    pub delta: f32,

    /// The timestamp at which the trial happened.
    pub timestamp: i64,
}

/// The reward assigned to a single exercise. Rewards are used to adjust an exercise's score based
/// on performance of related exercises.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct UnitReward {
    /// The ID of the unit to which the reward is attached.
    pub unit_id: Ustr,

    /// The reward assigned to the exercise. The value can be negative, zero, or positive.
    pub value: f32,

    /// The weight assigned to the reward. Rewards from closer units are given more weight than
    /// those from distant units.
    pub weight: f32,

    /// The timestamp at which the reward was assigned.
    pub timestamp: i64,
}

/// The type of the units stored in the dependency graph.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum UnitType {
    /// A single task, which the student is meant to perform and assess.
    Exercise,

    /// A set of related exercises. There are no dependencies between the exercises in a single
    /// lesson, so students could see them in any order. Lessons themselves can depend on other
    /// lessons or courses. There is also an implicit dependency between a lesson and the course to
    /// which it belongs.
    Lesson,

    /// A set of related lessons around one or more similar topics. Courses can depend on other
    /// lessons or courses.
    Course,
}

impl std::fmt::Display for UnitType {
    /// Implements the [Display](std::fmt::Display) trait for [`UnitType`].
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exercise => "Exercise".fmt(f),
            Self::Lesson => "Lesson".fmt(f),
            Self::Course => "Course".fmt(f),
        }
    }
}

/// Trait to convert asset paths to paths relative to the course library root.
pub trait NormalizePaths
where
    Self: Sized,
{
    /// Converts asset paths declared relative to `manifest_root` to paths relative to
    /// `library_root`.
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self>;
}

/// Resolves an asset path against its manifest directory and returns it relative to the library
/// root.
pub(crate) fn normalize_path(
    library_root: &VfsPath,
    manifest_root: &VfsPath,
    path_str: &str,
) -> Result<String> {
    let resolved_path = manifest_root.join(path_str)?;
    let library_path = library_root.as_str().trim_end_matches('/');
    let resolved = resolved_path.as_str();
    let relative = if library_path.is_empty() {
        resolved.trim_start_matches('/')
    } else {
        let remainder = resolved
            .strip_prefix(library_path)
            .ok_or_else(|| anyhow::anyhow!("asset path {resolved} is outside the library root"))?;
        ensure!(
            remainder.is_empty() || remainder.starts_with('/'),
            "asset path {resolved} is outside the library root"
        );
        remainder.trim_start_matches('/')
    };
    Ok(relative.to_string())
}

/// Trait to verify that the paths in the object are valid.
pub trait VerifyPaths
where
    Self: Sized,
{
    /// Checks that all the paths mentioned in the object exist in the virtual filesystem rooted at
    /// `root`.
    fn verify_paths(&self, root: &VfsPath) -> Result<bool>;
}

/// Trait to get the metadata from a lesson or course manifest.
pub trait GetMetadata {
    /// Returns the manifest's metadata.
    fn get_metadata(&self) -> Option<&BTreeMap<String, Vec<String>>>;
}

/// Trait to get the unit type from a manifest.
pub trait GetUnitType {
    /// Returns the type of the unit associated with the manifest.
    fn get_unit_type(&self) -> UnitType;
}

/// An asset attached to a unit, which could be used to store instructions, or present the material
/// introduced by a course or lesson. Paths are declared relative to the directory containing the
/// manifest.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum BasicAsset {
    /// An asset containing the path to a markdown file. The path should be declared relative to the
    /// directory containing the manifest.
    MarkdownAsset {
        /// The path to the markdown file.
        path: String,
    },

    /// An asset containing its content as a string.
    InlinedAsset {
        /// The content of the asset.
        content: String,

        /// An optional path to the original markdown file from which the content was loaded. The
        /// path should be declared relative to the directory containing the manifest. It is used
        /// to resolve relative paths to assets referenced in the markdown content.
        #[serde(default)]
        original_path: Option<String>,
    },

    /// An asset containing its content as a unique string. Useful for generating assets that are
    /// replicated across many units.
    InlinedUniqueAsset {
        /// The content of the asset.
        content: Ustr,

        /// An optional path to the original markdown file from which the content was loaded. The
        /// path should be declared relative to the directory containing the manifest. It is used
        /// to resolve relative paths to assets referenced in the markdown content.
        #[serde(default)]
        original_path: Option<String>,
    },
}

impl NormalizePaths for BasicAsset {
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self> {
        match &self {
            BasicAsset::InlinedAsset {
                content,
                original_path,
            } => {
                let normalized_path = original_path
                    .as_ref()
                    .map(|path| normalize_path(library_root, manifest_root, path))
                    .transpose()?; // grcov-excl-line
                Ok(BasicAsset::InlinedAsset {
                    content: content.clone(),
                    original_path: normalized_path,
                })
            }
            BasicAsset::InlinedUniqueAsset {
                content,
                original_path,
            } => {
                let normalized_path = original_path
                    .as_ref()
                    .map(|path| normalize_path(library_root, manifest_root, path))
                    .transpose()?; // grcov-excl-line
                Ok(BasicAsset::InlinedUniqueAsset {
                    content: *content,
                    original_path: normalized_path,
                })
            }
            BasicAsset::MarkdownAsset { path } => {
                let normalized_path = normalize_path(library_root, manifest_root, path)?;
                Ok(BasicAsset::MarkdownAsset {
                    path: normalized_path,
                })
            }
        }
    }
}

impl VerifyPaths for BasicAsset {
    fn verify_paths(&self, root: &VfsPath) -> Result<bool> {
        match &self {
            BasicAsset::InlinedAsset { .. } | BasicAsset::InlinedUniqueAsset { .. } => Ok(true), // grcov-excl-line
            BasicAsset::MarkdownAsset { path } => Ok(root.join(path)?.is_file()?),
        }
    }
}

//@<course-generator
/// A configuration used for generating special types of courses on the fly.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum CourseGenerator {
    /// The configuration for generating a knowledge base course. Currently, there are no
    /// configuration options, but the struct was added to implement the [GenerateManifests] trait
    /// and for future extensibility.
    KnowledgeBase(KnowledgeBaseConfig),

    /// The configuration for generating a literacy course.
    Literacy(LiteracyConfig),

    /// The configuration for generating a transcription course.
    Transcription(TranscriptionConfig),

    /// The configuration for generating an aural training course.
    AuralTraining(AuralTrainingConfig),
}
//>@course-generator

/// A struct holding the results from running a course generator.
#[derive(Debug, PartialEq)]
pub struct GeneratedCourse {
    /// The lessons and exercise manifests generated for the course.
    pub lessons: Vec<(LessonManifest, Vec<ExerciseManifest>)>,

    /// Updated course metadata. If None, the existing metadata is used.
    pub updated_metadata: Option<BTreeMap<String, Vec<String>>>,

    /// Updated course instructions. If None, the existing instructions are used.
    pub updated_instructions: Option<BasicAsset>,
}

/// The trait to return all the generated lesson and exercise manifests for a course.
pub trait GenerateManifests {
    /// Returns all the generated lesson and exercise manifests for a course.
    fn generate_manifests(
        &self,
        course_root: &VfsPath,
        course_manifest: &CourseManifest,
        preferences: &UserPreferences,
    ) -> Result<GeneratedCourse>;
}

impl GenerateManifests for CourseGenerator {
    fn generate_manifests(
        &self,
        course_root: &VfsPath,
        course_manifest: &CourseManifest,
        preferences: &UserPreferences,
    ) -> Result<GeneratedCourse> {
        match self {
            CourseGenerator::KnowledgeBase(config) => {
                config.generate_manifests(course_root, course_manifest, preferences)
            }
            CourseGenerator::Literacy(config) => {
                config.generate_manifests(course_root, course_manifest, preferences)
            }
            CourseGenerator::Transcription(config) => {
                config.generate_manifests(course_root, course_manifest, preferences)
            }
            CourseGenerator::AuralTraining(config) => {
                config.generate_manifests(course_root, course_manifest, preferences)
            }
        }
    }
}

/// The type of knowledge tested by an exercise.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum ExerciseType {
    /// Represents an exercise that tests mastery of factual knowledge. For example, an exercise
    /// asking students to name the notes in a D Major chord.
    Declarative,

    /// Represents an exercises that requires more complex actions to be performed. For example, an
    /// exercise asking students to play a D Major chords in a piano.
    #[default]
    Procedural,
}

/// A manifest describing the contents of a course.
#[derive(Builder, Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CourseManifest {
    /// The ID assigned to this course.
    ///
    /// For example, `music::instrument::guitar::basic_jazz_chords`.
    #[builder(setter(into))]
    pub id: Ustr,

    /// The name of the course to be presented to the user.
    ///
    /// For example, "Basic Jazz Chords on Guitar".
    #[builder(default)]
    #[serde(default)]
    pub name: String,

    /// The IDs of all dependencies of this course.
    #[builder(default)]
    #[serde(default)]
    pub dependencies: Vec<Ustr>,

    /// The IDs of the courses or lessons encompassed by this course expressed as a tuple (ID,
    ///weight). By default, all dependencies are encompassed with a weight of 1.0. Adding an entry
    /// to this list is only needed when:
    ///
    /// - A course or lesson that is not a dependency of this course is encompassed by it.
    /// - A dependency relationship does not always imply an encompassing one. In that case, such
    ///   dependencies should be added to this list with a weight of 0.0.
    ///  
    /// See the documentation of the [`graph`](crate::graph) and [`scheduler`](crate::scheduler)
    /// modules for a full explanation of this concept and how it is used to reduce reviews of
    /// exercises that are covered by those in other units.
    #[builder(default)]
    #[serde(default)]
    pub encompassed: Vec<(Ustr, f32)>,

    /// The IDs of the courses or lessons superseded by this course. If this course is mastered,
    /// then exercises from the superseded courses or lessons will no longer be shown to the
    /// student.
    #[builder(default)]
    #[serde(default)]
    pub superseded: Vec<Ustr>,

    /// An optional description of the course.
    #[builder(default)]
    #[serde(default)]
    pub description: Option<String>,

    /// An optional list of the course's authors.
    #[builder(default)]
    #[serde(default)]
    pub authors: Option<Vec<String>>,

    //@<lp-example-5
    //// A mapping of String keys to a list of String values. For example, ("genre", ["jazz"]) could
    /// be attached to a course named "Basic Jazz Chords on Guitar".
    ///
    /// The purpose of this metadata is to allow students to focus on more specific material during
    /// a study session which does not belong to a single lesson or course. For example, a student
    /// might want to only focus on guitar scales or ear training.
    #[builder(default)]
    #[serde(default)]
    pub metadata: Option<BTreeMap<String, Vec<String>>>,

    //>@lp-example-5
    /// An optional asset, which presents the material covered in the course.
    #[builder(default)]
    #[serde(default)]
    pub course_material: Option<BasicAsset>,

    /// An optional asset, which presents instructions common to all exercises in the course.
    #[builder(default)]
    #[serde(default)]
    pub course_instructions: Option<BasicAsset>,

    /// An optional configuration to generate material for this course. Generated courses allow
    /// easier creation of courses for specific purposes without requiring the manual creation of
    /// all the files a normal course would need.
    #[builder(default)]
    #[serde(default)]
    pub generator_config: Option<CourseGenerator>,
}

impl NormalizePaths for CourseManifest {
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self> {
        let mut clone = self.clone();
        match &self.course_instructions {
            None => (),
            Some(asset) => {
                clone.course_instructions =
                    Some(asset.normalize_paths(library_root, manifest_root)?);
            }
        }
        match &self.course_material {
            None => (),
            Some(asset) => {
                clone.course_material = Some(asset.normalize_paths(library_root, manifest_root)?);
            }
        }
        Ok(clone)
    }
}

impl VerifyPaths for CourseManifest {
    fn verify_paths(&self, root: &VfsPath) -> Result<bool> {
        // The paths mentioned in the instructions and material must both exist.
        let instructions_exist = match &self.course_instructions {
            None => true,
            Some(asset) => asset.verify_paths(root)?,
        };
        let material_exists = match &self.course_material {
            None => true,
            Some(asset) => asset.verify_paths(root)?,
        };
        Ok(instructions_exist && material_exists)
    }
}

impl GetMetadata for CourseManifest {
    fn get_metadata(&self) -> Option<&BTreeMap<String, Vec<String>>> {
        self.metadata.as_ref()
    }
}

impl GetUnitType for CourseManifest {
    fn get_unit_type(&self) -> UnitType {
        UnitType::Course
    }
}

/// A manifest describing the contents of a lesson.
#[derive(Builder, Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct LessonManifest {
    /// The ID assigned to this lesson.
    ///
    /// For example, `music::instrument::guitar::basic_jazz_chords::major_chords`.
    #[builder(setter(into))]
    pub id: Ustr,

    /// The IDs of all dependencies of this lesson.
    #[builder(default)]
    #[serde(default)]
    pub dependencies: Vec<Ustr>,

    /// The IDs of the courses or lessons encompassed by this lesson expressed as a tuple (ID,
    /// weight). By default, all dependencies are encompassed with a weight of 1.0. Adding an entry
    /// to this list is only needed when:
    ///
    /// - A course or lesson that is not a dependency of this lesson is encompassed by it.
    /// - A dependency relationship does not always imply an encompassing one. In that case, such
    ///   dependencies should be added to this list with a weight of 0.0.
    ///  
    /// See the documentation of the [`graph`](crate::graph) and [`scheduler`](crate::scheduler)
    /// modules for a full explanation of this concept and how it is used to reduce reviews of
    /// exercises that are covered by those in other units.
    #[builder(default)]
    #[serde(default)]
    pub encompassed: Vec<(Ustr, f32)>,

    ///The IDs of the courses or lessons superseded by this lesson. If this lesson is mastered, then
    /// exercises from the superseded courses or lessons will no longer be shown to the student.
    #[builder(default)]
    #[serde(default)]
    pub superseded: Vec<Ustr>,

    /// The ID of the course to which the lesson belongs.
    #[builder(setter(into))]
    pub course_id: Ustr,

    /// The name of the lesson to be presented to the user.
    ///
    /// For example, "Basic Jazz Major Chords".
    #[builder(default)]
    #[serde(default)]
    pub name: String,

    /// An optional description of the lesson.
    #[builder(default)]
    #[serde(default)]
    pub description: Option<String>,

    //// A mapping of String keys to a list of String values. For example, ("key", ["C"]) could
    /// be attached to a lesson named "C Major Scale". The purpose is the same as the metadata
    /// stored in the course manifest but allows finer control over which lessons are selected.
    #[builder(default)]
    #[serde(default)]
    pub metadata: Option<BTreeMap<String, Vec<String>>>,

    /// An optional asset, which presents the material covered in the lesson.
    #[builder(default)]
    #[serde(default)]
    pub lesson_material: Option<BasicAsset>,

    /// An optional asset, which presents instructions common to all exercises in the lesson.
    #[builder(default)]
    #[serde(default)]
    pub lesson_instructions: Option<BasicAsset>,
}

impl NormalizePaths for LessonManifest {
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self> {
        let mut clone = self.clone();
        if let Some(asset) = &self.lesson_instructions {
            clone.lesson_instructions = Some(asset.normalize_paths(library_root, manifest_root)?);
        }
        if let Some(asset) = &self.lesson_material {
            clone.lesson_material = Some(asset.normalize_paths(library_root, manifest_root)?);
        }
        Ok(clone)
    }
}

impl VerifyPaths for LessonManifest {
    fn verify_paths(&self, root: &VfsPath) -> Result<bool> {
        // The paths mentioned in the instructions and material must both exist.
        let instruction_exists = match &self.lesson_instructions {
            None => true,
            Some(asset) => asset.verify_paths(root)?,
        };
        let material_exists = match &self.lesson_material {
            None => true,
            Some(asset) => asset.verify_paths(root)?,
        };
        Ok(instruction_exists && material_exists)
    }
}

impl GetMetadata for LessonManifest {
    fn get_metadata(&self) -> Option<&BTreeMap<String, Vec<String>>> {
        self.metadata.as_ref()
    }
}

impl GetUnitType for LessonManifest {
    fn get_unit_type(&self) -> UnitType {
        UnitType::Lesson
    }
}

/// The asset storing the material of a particular exercise. Paths are declared relative to the
/// directory containing the manifest.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum ExerciseAsset {
    /// A basic asset storing the material of the exercise.
    BasicAsset(BasicAsset),

    /// An asset representing a flashcard with a front and back each stored in a markdown file. The
    /// paths should be declared relative to the directory containing the manifest.
    FlashcardAsset {
        /// The path to the file containing the front of the flashcard.
        front_path: String,

        /// The path to the file containing the back of the flashcard. This path is optional,
        /// because a flashcard is not required to provide an answer. For example, the exercise is
        /// open-ended, or it is referring to an external resource which contains the exercise and
        /// possibly the answer.
        #[serde(default)]
        back_path: Option<String>,
    },

    /// An asset representing a flashcard with a front and back with the content of both stored as
    /// strings.
    InlineFlashcardAsset {
        /// The content of the front of the flashcard.
        front_content: String,

        /// The content of the back of the flashcard. This field is optional, because a flashcard
        /// is not required to provide an answer. For example, the exercise is open-ended, or it is
        /// referring to an external resource which contains the exercise and possibly the answer.
        #[serde(default)]
        back_content: Option<String>,

        /// An optional path to the original markdown file containing the front of the flashcard,
        /// relative to the directory containing the manifest. It can be used to resolve relative
        /// paths to assets referenced in the front content.
        #[serde(default)]
        front_original_path: Option<String>,

        /// An optional path to the original markdown file containing the back of the flashcard,
        /// relative to the directory containing the manifest. It can be used to resolve relative
        /// paths to assets referenced in the front content.
        #[serde(default)]
        back_original_path: Option<String>,
    },

    /// An asset representing a literacy exercise.
    LiteracyAsset {
        /// The type of the lesson.
        lesson_type: LiteracyLessonType,

        /// The examples to use in the lesson's exercise. Each example can optionally be paired
        /// with an answer, such as a translation into another script, and an optional practice
        /// exercise for extra practice outside Trane.
        #[serde(default)]
        examples: Vec<(String, Option<String>, Option<String>)>,

        /// The exceptions to the examples to use in the lesson's exercise. Each exception can
        /// optionally be paired with an answer, such as a translation into another script, and an
        /// optional practice exercise for extra practice outside Trane.
        #[serde(default)]
        exceptions: Vec<(String, Option<String>, Option<String>)>,
    },

    /// An asset for an aural training exercise.
    AuralTrainingAsset(AuralTrainingAsset),

    /// An asset which stores a link to a SoundSlice.
    SoundSliceAsset {
        /// The link to the SoundSlice asset.
        link: String,

        /// An optional description of the exercise tied to this asset. For example, "Play this
        /// slice in the key of D Major" or "Practice measures 1 through 4". A missing description
        /// implies the entire slice should be practiced as is.
        #[serde(default)]
        description: Option<String>,

        /// An optional path to a MusicXML file containing the sheet music for the exercise. The path
        /// should be declared relative to the directory containing the manifest.
        #[serde(default)]
        backup: Option<String>,
    },

    /// A transcription asset, containing an exercise's content and an optional external link to the
    /// audio for the exercise.
    TranscriptionAsset {
        /// The content of the exercise.
        #[serde(default)]
        content: String,

        /// An optional link to the audio for the exercise.
        #[serde(default)]
        external_link: Option<TranscriptionLink>,
    },
}

/// The files used by an aural training exercise. The audio and clean score are always present.
/// The remaining files are optional and represent alternative scores or audio tracks for
/// exercises that ask the student to perform a single line over a backing track.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AuralTrainingAsset {
    /// The type of lesson for which the exercise is intended.
    pub lesson_type: AuralTrainingLessonType,

    /// The path to the audio of the exercise.
    pub audio_path: String,

    /// The path to the clean score of the exercise, without solfège or rhythm syllables.
    pub score_path: String,

    /// The path to the score with movable do solfège using the do-based minor convention.
    #[serde(default)]
    pub do_based_minor_path: Option<String>,

    /// The path to the score with movable do solfège using the la-based minor convention.
    #[serde(default)]
    pub la_based_minor_path: Option<String>,

    /// The path to the score with fixed do solfège.
    #[serde(default)]
    pub fixed_do_path: Option<String>,

    /// The path to the score with takadimi rhythm syllables.
    #[serde(default)]
    pub takadimi_path: Option<String>,

    /// The path to the audio containing only the line the student has to perform.
    #[serde(default)]
    pub target_path: Option<String>,

    /// The path to the backing track with the line the student has to perform removed.
    #[serde(default)]
    pub backing_path: Option<String>,
}

impl NormalizePaths for AuralTrainingAsset {
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self> {
        let normalize_optional = |path: &Option<String>| {
            path.as_ref()
                .map(|path| normalize_path(library_root, manifest_root, path))
                .transpose()
        };

        Ok(AuralTrainingAsset {
            lesson_type: self.lesson_type,
            audio_path: normalize_path(library_root, manifest_root, &self.audio_path)?,
            score_path: normalize_path(library_root, manifest_root, &self.score_path)?,
            do_based_minor_path: normalize_optional(&self.do_based_minor_path)?,
            la_based_minor_path: normalize_optional(&self.la_based_minor_path)?,
            fixed_do_path: normalize_optional(&self.fixed_do_path)?,
            takadimi_path: normalize_optional(&self.takadimi_path)?,
            target_path: normalize_optional(&self.target_path)?,
            backing_path: normalize_optional(&self.backing_path)?,
        })
    }
}

impl VerifyPaths for AuralTrainingAsset {
    fn verify_paths(&self, root: &VfsPath) -> Result<bool> {
        let mut paths = vec![self.audio_path.as_str(), self.score_path.as_str()];
        for path in [
            &self.do_based_minor_path,
            &self.la_based_minor_path,
            &self.fixed_do_path,
            &self.takadimi_path,
            &self.target_path,
            &self.backing_path,
        ]
        .into_iter()
        .flatten()
        {
            paths.push(path);
        }

        for path in paths {
            if !root.join(path)?.is_file()? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl NormalizePaths for ExerciseAsset {
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self> {
        match &self {
            // grcov-excl-start
            ExerciseAsset::BasicAsset(asset) => Ok(ExerciseAsset::BasicAsset(
                asset.normalize_paths(library_root, manifest_root)?,
            )),
            // grcov-excl-stop
            ExerciseAsset::FlashcardAsset {
                front_path,
                back_path,
            } => {
                let normalized_front_path =
                    normalize_path(library_root, manifest_root, front_path)?;
                let normalized_back_path = if let Some(back_path) = back_path {
                    Some(normalize_path(library_root, manifest_root, back_path)?)
                } else {
                    None // grcov-excl-line
                };
                Ok(ExerciseAsset::FlashcardAsset {
                    front_path: normalized_front_path,
                    back_path: normalized_back_path,
                })
            }
            ExerciseAsset::InlineFlashcardAsset {
                front_content,
                back_content,
                front_original_path,
                back_original_path,
            } => {
                let normalized_front_path = front_original_path
                    .as_ref()
                    .map(|path| normalize_path(library_root, manifest_root, path))
                    .transpose()?; // grcov-excl-line
                let normalized_back_path = back_original_path
                    .as_ref()
                    .map(|path| normalize_path(library_root, manifest_root, path))
                    .transpose()?; // grcov-excl-line
                Ok(ExerciseAsset::InlineFlashcardAsset {
                    front_content: front_content.clone(),
                    back_content: back_content.clone(),
                    front_original_path: normalized_front_path,
                    back_original_path: normalized_back_path,
                })
            }
            ExerciseAsset::LiteracyAsset { .. } | ExerciseAsset::TranscriptionAsset { .. } => {
                Ok(self.clone()) // grcov-excl-line
            }
            ExerciseAsset::AuralTrainingAsset(asset) => Ok(ExerciseAsset::AuralTrainingAsset(
                asset.normalize_paths(library_root, manifest_root)?,
            )),
            ExerciseAsset::SoundSliceAsset {
                link,
                description,
                backup,
            } => match backup {
                None => Ok(self.clone()),
                Some(path) => {
                    let normalized_path = normalize_path(library_root, manifest_root, path)?;
                    Ok(ExerciseAsset::SoundSliceAsset {
                        link: link.clone(),
                        description: description.clone(),
                        backup: Some(normalized_path),
                    })
                }
            },
        }
    }
}

impl VerifyPaths for ExerciseAsset {
    fn verify_paths(&self, root: &VfsPath) -> Result<bool> {
        match &self {
            ExerciseAsset::BasicAsset(asset) => asset.verify_paths(root),
            ExerciseAsset::FlashcardAsset {
                front_path,
                back_path,
            } => {
                let front_path = root.join(front_path)?;
                if let Some(back_path) = back_path {
                    // The paths to the front and back of the flashcard must both exist.
                    let back_path = root.join(back_path)?;
                    Ok(front_path.is_file()? && back_path.is_file()?)
                } else {
                    // If the back of the flashcard is missing, then the front must exist.
                    Ok(front_path.is_file()?)
                }
            }
            ExerciseAsset::InlineFlashcardAsset { .. } => Ok(true),
            ExerciseAsset::LiteracyAsset { .. } | ExerciseAsset::TranscriptionAsset { .. } => {
                Ok(true)
            }
            ExerciseAsset::AuralTrainingAsset(asset) => asset.verify_paths(root),
            ExerciseAsset::SoundSliceAsset { backup, .. } => match backup {
                None => Ok(true),
                Some(path) => {
                    // The backup path must exist.
                    Ok(root.join(path)?.is_file()?)
                }
            },
        }
    }
}

/// Manifest describing a single exercise.
#[derive(Builder, Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ExerciseManifest {
    /// The ID assigned to this exercise.
    ///
    /// For example, `music::instrument::guitar::basic_jazz_chords::major_chords::exercise_1`.
    #[builder(setter(into))]
    pub id: Ustr,

    /// The ID of the lesson to which this exercise belongs.
    #[builder(setter(into))]
    pub lesson_id: Ustr,

    /// The ID of the course to which this exercise belongs.
    #[builder(setter(into))]
    pub course_id: Ustr,

    /// The name of the exercise to be presented to the user.
    ///
    /// For example, "Exercise 1".
    #[builder(default)]
    #[serde(default)]
    pub name: String,

    /// An optional description of the exercise.
    #[builder(default)]
    #[serde(default)]
    pub description: Option<String>,

    /// The type of knowledge the exercise tests.
    #[builder(default)]
    #[serde(default)]
    pub exercise_type: ExerciseType,

    /// The asset containing the exercise itself.
    pub exercise_asset: ExerciseAsset,
}

impl NormalizePaths for ExerciseManifest {
    fn normalize_paths(&self, library_root: &VfsPath, manifest_root: &VfsPath) -> Result<Self> {
        let mut clone = self.clone();
        clone.exercise_asset = clone
            .exercise_asset
            .normalize_paths(library_root, manifest_root)?;
        Ok(clone)
    }
}

impl VerifyPaths for ExerciseManifest {
    fn verify_paths(&self, root: &VfsPath) -> Result<bool> {
        self.exercise_asset.verify_paths(root)
    }
}

impl GetUnitType for ExerciseManifest {
    fn get_unit_type(&self) -> UnitType {
        UnitType::Exercise
    }
}

/// An exercise score along with additional heuristics for filtering exercises into the final batch.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ExerciseScore {
    /// The value of the mastery score of the exercise computed from all previous trials, as a value
    /// between 0.0 and 5.0.
    #[serde(default)]
    pub value: f32,

    /// A value between 0 and 1 representing the urgency to review the exercise.
    #[serde(default)]
    pub urgency: f32,

    /// A value representing the trend at which the exercise's score is changing. A positive value
    /// means the score is increasing, a negative value means the score is decreasing, and a value
    /// close to zero means the score is stable. A value of None means there is not enough data to
    /// compute a reliable velocity.
    #[serde(default)]
    pub velocity: Option<f32>,
}

/// The score at which fractional selection reaches 100% of lesson candidates.
pub const FULL_CANDIDATES_SCORE: f32 = 4.0;

/// Options to control the passing score. Instead of a binary decision of whether a unit should
/// block its dependents, Trane allows a more gradual transition so that a single unit without very
/// high scores does not block progress along a path.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PassingScoreOptions {
    /// Instead of adding all the exercises of a passing score, the scheduler adds this fraction
    /// of the exercises when the score of a unit is exactly passing_score and gradually ramps up
    /// to adding all the exercises as the score increases.
    pub min_fraction: f32,

    /// The minimum score of a unit required to move on to the unit's dependents. Because of the
    /// gradual transition achieved by min_fraction, this score can be made lower than it would be
    /// otherwise.
    pub min_score: f32,

    /// The minimum average number of trials per exercise required to move on to the unit's
    /// dependents. Prevents moving on from this lesson too early without sufficient evidence of
    /// mastery.
    pub min_avg_trials: f32,
}

impl Default for PassingScoreOptions {
    fn default() -> Self {
        PassingScoreOptions {
            min_score: 3.0,
            min_fraction: 0.5,
            min_avg_trials: 1.8,
        }
    }
}

impl PassingScoreOptions {
    /// Verifies that the options are valid.
    pub fn verify(&self) -> Result<()> {
        if self.min_score < 0.0 || self.min_score >= FULL_CANDIDATES_SCORE {
            bail!("invalid minimum score: {}", self.min_score);
        }

        if self.min_fraction < 0.0 || self.min_fraction > 1.0 {
            bail!("invalid minimum fraction: {}", self.min_fraction);
        }

        if self.min_avg_trials < 1.0 {
            bail!("invalid minimum average trials: {}", self.min_avg_trials);
        }
        Ok(())
    }
}

/// A mastery window consists a range of scores and the percentage of the total exercises in the
/// batch returned by the scheduler that will fall within that range.
///
/// Mastery windows are used by the scheduler to control the amount of exercises for a given range
/// of difficulty given to the student to try to keep an optimal balance. For example, exercises
/// that are already fully mastered should not be shown very often lest the student becomes bored.
/// Very difficult exercises should not be shown too often either lest the student becomes
/// frustrated.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct MasteryWindow {
    /// The percentage of the exercises in each batch returned by the scheduler whose scores should
    /// fall within this window. Percentages might be adjusted by the scheduler based on the success
    /// rate of the exercises shown to the student, but this value provides the target.
    pub percentage: f32,

    /// The range of scores which fall on this window. Scores whose values are in the range
    /// `[range.0, range.1)` fall within this window. If `range.1` is equal to 5.0 (the float
    /// representation of the maximum possible score), then the range becomes inclusive.
    pub range: (f32, f32),
}

impl MasteryWindow {
    /// Returns whether the given score falls within this window.
    #[must_use]
    pub fn in_window(&self, score: f32) -> bool {
        // Handle the special case of the window containing the maximum score. Scores greater than
        // 5.0 are allowed because float comparison is not exact.
        if self.range.1 >= 5.0 && score >= 5.0 {
            return true;
        }

        // Return true if the score falls within the range `[range.0, range.1)`.
        self.range.0 <= score && score < self.range.1
    }
}

/// Options to control how the scheduler selects exercises.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SchedulerOptions {
    /// The maximum number of candidates to return each time the scheduler is called.
    pub batch_size: usize,

    /// The number of recently failed exercises to re-schedule as a fraction of the batch size.
    pub relearn_fraction: f32,

    /// The options of the new mastery window. That is, the window of exercises that have not
    /// received a score so far.
    pub new_window_opts: MasteryWindow,

    /// The options of the target mastery window. That is, the window of exercises that lie outside
    /// the user's current abilities.
    pub target_window_opts: MasteryWindow,

    /// The options of the current mastery window. That is, the window of exercises that lie
    /// slightly outside the user's current abilities.
    pub current_window_opts: MasteryWindow,

    /// The options of the easy mastery window. That is, the window of exercises that lie well
    /// within the user's current abilities.
    pub easy_window_opts: MasteryWindow,

    /// The options for the mastered mastery window. That is, the window of exercises that the user
    /// has properly mastered.
    pub mastered_window_opts: MasteryWindow,

    /// The options to control how the scheduler decides when to move on to the dependents of a
    /// unit.
    pub passing_score: PassingScoreOptions,

    /// The minimum score required to supersede a unit. If unit A is superseded by B, then the
    /// exercises from unit A will not be shown once the score of unit B is greater than or equal to
    /// this value.
    pub superseding_score: f32,

    /// The number of trials to retrieve to compute an exercise's score.
    pub num_trials: u32,

    /// The number of deltas to retrieve to compute an exercise's score.
    pub num_deltas: u32,

    /// The number of rewards to retrieve from the practice rewards to compute a unit's reward.
    pub num_rewards: u32,

    /// The maximum number of lessons in progress to include in a batch. A lesson is in progress if
    /// it's not been seen before or its score is below the target window's range. The limit
    /// prevents the student from splitting attention between too many new or difficult lessons.
    pub max_lessons_in_progress: usize,
}

impl SchedulerOptions {
    #[must_use]
    fn float_equals(f1: f32, f2: f32) -> bool {
        (f1 - f2).abs() < f32::EPSILON
    }

    /// Verifies that the scheduler options are valid.
    pub fn verify(&self) -> Result<()> {
        // The batch size must be greater than 0, the relearn fraction must be between 0.0 and 1.0,
        // and the passing options must be valid.
        if self.batch_size == 0 {
            bail!("invalid scheduler options: batch_size must be greater than 0");
        }
        if self.relearn_fraction < 0.0 || self.relearn_fraction > 1.0 {
            bail!("invalid scheduler options: relearn_fraction must be between 0.0 and 1.0");
        }
        self.passing_score.verify()?;

        // The sum of the percentages of the mastery windows must be 1.0.
        if !Self::float_equals(
            self.mastered_window_opts.percentage
                + self.easy_window_opts.percentage
                + self.current_window_opts.percentage
                + self.target_window_opts.percentage
                + self.new_window_opts.percentage,
            1.0,
        ) {
            bail!(
                "invalid scheduler options: the sum of the percentages of the mastery windows \
                must be 1.0"
            );
        }

        // The new window's range must start at 0.0.
        if !Self::float_equals(self.new_window_opts.range.0, 0.0) {
            bail!("invalid scheduler options: the new window's range must start at 0.0");
        }

        // The mastered window's range must end at 5.0.
        if !Self::float_equals(self.mastered_window_opts.range.1, 5.0) {
            bail!("invalid scheduler options: the mastered window's range must end at 5.0");
        }

        // There must be no gaps in the mastery windows.
        if !Self::float_equals(
            self.new_window_opts.range.1,
            self.target_window_opts.range.0,
        ) || !Self::float_equals(
            self.target_window_opts.range.1,
            self.current_window_opts.range.0,
        ) || !Self::float_equals(
            self.current_window_opts.range.1,
            self.easy_window_opts.range.0,
        ) || !Self::float_equals(
            self.easy_window_opts.range.1,
            self.mastered_window_opts.range.0,
        ) {
            bail!("invalid scheduler options: there must be no gaps in the mastery windows");
        }

        // The maximum number of lessons in progress must be at least 1.
        if self.max_lessons_in_progress == 0 {
            bail!("invalid scheduler options: max_lessons_in_progress must be greater than 0");
        }

        Ok(())
    }
}

impl Default for SchedulerOptions {
    /// Returns the default scheduler options.
    fn default() -> Self {
        // Consider an exercise to be new if its score is less than 0.1. In reality, all such
        // exercises will have a score of 0.0, but we add a small margin to make this window act
        // like all the others.
        SchedulerOptions {
            batch_size: 50,
            relearn_fraction: 0.1,
            new_window_opts: MasteryWindow {
                percentage: 0.2,
                range: (0.0, 0.1),
            },
            target_window_opts: MasteryWindow {
                percentage: 0.2,
                range: (0.1, 2.5),
            },
            current_window_opts: MasteryWindow {
                percentage: 0.3,
                range: (2.5, 3.75),
            },
            easy_window_opts: MasteryWindow {
                percentage: 0.2,
                range: (3.75, 4.5),
            },
            mastered_window_opts: MasteryWindow {
                percentage: 0.1,
                range: (4.5, 5.0),
            },
            passing_score: PassingScoreOptions::default(),
            superseding_score: 4.0,
            num_trials: 20,
            num_deltas: 10,
            num_rewards: 10,
            max_lessons_in_progress: 10,
        }
    }
}

/// Represents the scheduler's options that can be customized by the user.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct SchedulerPreferences {
    /// The maximum number of candidates to return each time the scheduler is called.
    #[serde(default)]
    pub batch_size: Option<usize>,
}

/// Represents a repository containing Trane courses.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RepositoryMetadata {
    /// The ID of the repository, which is also used to name the directory.
    pub id: String,

    /// The URL of the repository.
    pub url: String,
}

//@<user-preferences
/// The user-specific configuration
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct UserPreferences {
    /// The preferences for generating transcription courses.
    #[serde(default)]
    pub transcription: Option<TranscriptionPreferences>,

    /// The preferences for customizing the behavior of the scheduler.
    #[serde(default)]
    pub scheduler: Option<SchedulerPreferences>,

    /// The paths to ignore when opening the course library. The paths are relative to the
    /// repository root. All child paths are also ignored. For example, adding the directory
    /// "foo/bar" will ignore any courses in "foo/bar" or any of its subdirectories.
    #[serde(default)]
    pub ignored_paths: Vec<String>,
}
//>@user-preferences

#[cfg(test)]
#[cfg_attr(coverage, coverage(off))]
mod test {
    use crate::data::*;
    use vfs::VfsPath;

    // Verifies the conversion of mastery scores to float values.
    #[test]
    fn score_to_float() {
        assert_eq!(1.0, MasteryScore::One.float_score());
        assert_eq!(2.0, MasteryScore::Two.float_score());
        assert_eq!(3.0, MasteryScore::Three.float_score());
        assert_eq!(4.0, MasteryScore::Four.float_score());
        assert_eq!(5.0, MasteryScore::Five.float_score());

        assert_eq!(1.0, f32::try_from(MasteryScore::One).unwrap());
        assert_eq!(2.0, f32::try_from(MasteryScore::Two).unwrap());
        assert_eq!(3.0, f32::try_from(MasteryScore::Three).unwrap());
        assert_eq!(4.0, f32::try_from(MasteryScore::Four).unwrap());
        assert_eq!(5.0, f32::try_from(MasteryScore::Five).unwrap());
    }

    /// Verifies the conversion of floats to mastery scores.
    #[test]
    fn float_to_score() {
        assert_eq!(MasteryScore::One, MasteryScore::try_from(1.0).unwrap());
        assert_eq!(MasteryScore::Two, MasteryScore::try_from(2.0).unwrap());
        assert_eq!(MasteryScore::Three, MasteryScore::try_from(3.0).unwrap());
        assert_eq!(MasteryScore::Four, MasteryScore::try_from(4.0).unwrap());
        assert_eq!(MasteryScore::Five, MasteryScore::try_from(5.0).unwrap());
        assert!(MasteryScore::try_from(-1.0).is_err());
        assert!(MasteryScore::try_from(0.0).is_err());
        assert!(MasteryScore::try_from(3.5).is_err());
        assert!(MasteryScore::try_from(5.1).is_err());
    }

    /// Verifies that each type of manifest returns the correct unit type.
    #[test]
    fn get_unit_type() {
        assert_eq!(
            UnitType::Course,
            CourseManifestBuilder::default()
                .id("test")
                .name("Test".to_string())
                .dependencies(vec![])
                .build()
                .unwrap()
                .get_unit_type()
        );
        assert_eq!(
            UnitType::Lesson,
            LessonManifestBuilder::default()
                .id("test")
                .course_id("test")
                .name("Test".to_string())
                .dependencies(vec![])
                .build()
                .unwrap()
                .get_unit_type()
        );
        assert_eq!(
            UnitType::Exercise,
            ExerciseManifestBuilder::default()
                .id("test")
                .course_id("test")
                .lesson_id("test")
                .name("Test".to_string())
                .exercise_type(ExerciseType::Procedural)
                .exercise_asset(ExerciseAsset::FlashcardAsset {
                    front_path: "front.png".to_string(),
                    back_path: Some("back.png".to_string()),
                })
                .build()
                .unwrap()
                .get_unit_type()
        );
    }

    /// Verifies the `NormalizePaths` trait works for a `SoundSlice` asset.
    #[test]
    fn soundslice_normalize_paths() -> Result<()> {
        let library_root = VfsPath::new(vfs::MemoryFS::new());
        let manifest_root = library_root.join("course")?;
        let soundslice = ExerciseAsset::SoundSliceAsset {
            link: "https://www.soundslice.com/slices/QfZcc/".to_string(),
            description: Some("Test".to_string()),
            backup: None,
        };
        soundslice.normalize_paths(&library_root, &manifest_root)?;

        let temp_dir = tempfile::tempdir()?;
        let library_root = VfsPath::new(vfs::PhysicalFS::new(temp_dir.path()));
        let manifest_root = library_root.join("course")?;
        std::fs::write(temp_dir.path().join("backup"), "backup")?;
        let soundslice = ExerciseAsset::SoundSliceAsset {
            link: "https://www.soundslice.com/slices/QfZcc/".to_string(),
            description: Some("Test".to_string()),
            backup: Some("/backup".to_string()),
        };
        let normalized = soundslice.normalize_paths(&library_root, &manifest_root)?;
        assert_eq!(
            normalized,
            ExerciseAsset::SoundSliceAsset {
                link: "https://www.soundslice.com/slices/QfZcc/".to_string(),
                description: Some("Test".to_string()),
                backup: Some("backup".to_string()),
            }
        );
        Ok(())
    }

    /// Tests that the `VerifyPaths` trait works for a `SoundSlice` asset.
    #[test]
    fn soundslice_verify_paths() -> Result<()> {
        let soundslice = ExerciseAsset::SoundSliceAsset {
            link: "https://www.soundslice.com/slices/QfZcc/".to_string(),
            description: Some("Test".to_string()),
            backup: None,
        };
        let root = VfsPath::new(vfs::PhysicalFS::new("."));
        assert!(soundslice.verify_paths(&root)?);

        let soundslice = ExerciseAsset::SoundSliceAsset {
            link: "https://www.soundslice.com/slices/QfZcc/".to_string(),
            description: Some("Test".to_string()),
            backup: Some("./bad_file".to_string()),
        };
        assert!(!soundslice.verify_paths(&root)?);
        Ok(())
    }

    /// Tests that the `VerifyPaths` trait works for a flashcard asset.
    #[test]
    fn flashcard_verify_paths() -> Result<()> {
        // Verify a flashcard with no back.
        let temp_dir = tempfile::tempdir()?;
        let front_file = tempfile::NamedTempFile::new_in(temp_dir.path())?;
        let root = VfsPath::new(vfs::PhysicalFS::new(temp_dir.path()));
        let flashcard_asset = ExerciseAsset::FlashcardAsset {
            front_path: front_file
                .path()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_string(),
            back_path: None,
        };
        assert!(flashcard_asset.verify_paths(&root)?);

        // Verify a flashcard with front and back.
        let back_file = tempfile::NamedTempFile::new_in(temp_dir.path())?;
        let flashcard_asset = ExerciseAsset::FlashcardAsset {
            front_path: front_file
                .path()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_string(),
            back_path: Some(
                back_file
                    .path()
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_string(),
            ),
        };
        assert!(flashcard_asset.verify_paths(&root)?);

        // Verify an inlined flashcard.
        let flashcard_asset = ExerciseAsset::InlineFlashcardAsset {
            front_content: "Front".to_string(),
            back_content: Some("Back".to_string()),
            front_original_path: None,
            back_original_path: None,
        };
        assert!(flashcard_asset.verify_paths(&root)?);

        // Verify a flashcard with a basic asset.
        let basic_asset = ExerciseAsset::BasicAsset(BasicAsset::MarkdownAsset {
            path: front_file
                .path()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_string(),
        });
        assert!(basic_asset.verify_paths(&root)?);
        Ok(())
    }

    /// Tests that the `VerifyPaths` trait works for a literacy asset.
    #[test]
    fn literacy_verify_paths() -> Result<()> {
        let temp_dir = tempfile::tempdir()?;
        let literacy_asset = ExerciseAsset::LiteracyAsset {
            lesson_type: LiteracyLessonType::Reading,
            examples: vec![
                ("C".to_string(), None, None),
                (
                    "D".to_string(),
                    Some("d".to_string()),
                    Some("Practice D".to_string()),
                ),
            ],
            exceptions: vec![("E".to_string(), None, None)],
        };
        let root = VfsPath::new(vfs::PhysicalFS::new(temp_dir.path()));
        assert!(literacy_asset.verify_paths(&root)?);
        Ok(())
    }

    /// Verifies the `Display` trait for each unit type.
    #[test]
    fn unit_type_display() {
        assert_eq!("Course", UnitType::Course.to_string());
        assert_eq!("Lesson", UnitType::Lesson.to_string());
        assert_eq!("Exercise", UnitType::Exercise.to_string());
    }

    /// Verifies that normalizing a path works with the path to a valid file.
    #[test]
    fn normalize_good_path() -> Result<()> {
        let temp_dir = tempfile::tempdir()?;
        let library_root = VfsPath::new(vfs::PhysicalFS::new(temp_dir.path()));
        let manifest_root = library_root.join("course")?;
        let normalized_path = normalize_path(&library_root, &manifest_root, "asset.md")?;
        assert_eq!("course/asset.md", normalized_path);
        Ok(())
    }

    /// Verifies that a path is trimmed to a library-root-relative value.
    #[test]
    fn normalize_path_trims_library_root_prefix() -> Result<()> {
        let root = VfsPath::new(vfs::MemoryFS::new());
        let library_root = root.join("library")?;
        let manifest_root = library_root.join("course")?;
        let normalized_path = normalize_path(&library_root, &manifest_root, "asset.md")?;
        assert_eq!("course/asset.md", normalized_path);
        Ok(())
    }

    /// Verifies that normalizing an absolute path returns the original path.
    #[test]
    fn normalize_absolute_path() -> Result<()> {
        let library_root = VfsPath::new(vfs::MemoryFS::new());
        let manifest_root = library_root.join("course")?;
        let normalized_path = normalize_path(&library_root, &manifest_root, "/absolute/path")?;
        assert_eq!("absolute/path", normalized_path);
        Ok(())
    }

    /// Verifies that normalizing a path fails with the path to a missing file.
    #[test]
    fn normalize_bad_path() -> Result<()> {
        let root = VfsPath::new(vfs::MemoryFS::new());
        let library_root = root.join("library")?;
        let manifest_root = library_root.join("course")?;
        assert!(normalize_path(&library_root, &manifest_root, "../../outside").is_err());
        Ok(())
    }

    /// Verifies that a similarly prefixed directory is not treated as the library root.
    #[test]
    fn normalize_path_rejects_root_prefix_collision() -> Result<()> {
        let root = VfsPath::new(vfs::MemoryFS::new());
        let library_root = root.join("library")?;
        let manifest_root = root.join("library_backup")?;
        assert!(normalize_path(&library_root, &manifest_root, "asset.md").is_err());
        Ok(())
    }

    /// Verifies that the original paths of inlined assets are normalized against the manifest
    /// directory.
    #[test]
    fn normalize_inlined_asset_paths() -> Result<()> {
        let library_root = VfsPath::new(vfs::MemoryFS::new());
        let manifest_root = library_root.join("course/lesson")?;

        let inlined = BasicAsset::InlinedAsset {
            content: "content".to_string(),
            original_path: Some("instructions.md".to_string()),
        };
        assert_eq!(
            inlined.normalize_paths(&library_root, &manifest_root)?,
            BasicAsset::InlinedAsset {
                content: "content".to_string(),
                original_path: Some("course/lesson/instructions.md".to_string()),
            }
        );

        let inlined_unique = BasicAsset::InlinedUniqueAsset {
            content: Ustr::from("content"),
            original_path: Some("instructions.md".to_string()),
        };
        assert_eq!(
            inlined_unique.normalize_paths(&library_root, &manifest_root)?,
            BasicAsset::InlinedUniqueAsset {
                content: Ustr::from("content"),
                original_path: Some("course/lesson/instructions.md".to_string()),
            }
        );

        let inline_flashcard = ExerciseAsset::InlineFlashcardAsset {
            front_content: "front".to_string(),
            back_content: Some("back".to_string()),
            front_original_path: Some("card.front.md".to_string()),
            back_original_path: Some("../shared/card.back.md".to_string()),
        };
        assert_eq!(
            inline_flashcard.normalize_paths(&library_root, &manifest_root)?,
            ExerciseAsset::InlineFlashcardAsset {
                front_content: "front".to_string(),
                back_content: Some("back".to_string()),
                front_original_path: Some("course/lesson/card.front.md".to_string()),
                back_original_path: Some("course/shared/card.back.md".to_string()),
            }
        );
        Ok(())
    }

    /// Verifies the default scheduler options are valid.
    #[test]
    fn valid_default_scheduler_options() {
        let options = SchedulerOptions::default();
        assert!(options.verify().is_ok());
    }

    /// Verifies scheduler options with a batch size of 0 are invalid.
    #[test]
    fn scheduler_options_invalid_batch_size() {
        let options = SchedulerOptions {
            batch_size: 0,
            ..Default::default()
        };
        assert!(options.verify().is_err());
    }

    /// Verifies scheduler options with an invalid relearn fraction are invalid.
    #[test]
    fn scheduler_options_invalid_relearn_fraction() {
        let options = SchedulerOptions {
            relearn_fraction: -0.1,
            ..Default::default()
        };
        assert!(options.verify().is_err());

        let options = SchedulerOptions {
            relearn_fraction: 1.1,
            ..Default::default()
        };
        assert!(options.verify().is_err());
    }

    /// Verifies scheduler options with an invalid mastered window range are invalid.
    #[test]
    fn scheduler_options_invalid_mastered_window() {
        let mut options = SchedulerOptions::default();
        options.mastered_window_opts.range.1 = 4.9;
        assert!(options.verify().is_err());
    }

    /// Verifies scheduler options with an invalid new window range are invalid.
    #[test]
    fn scheduler_options_invalid_new_window() {
        let mut options = SchedulerOptions::default();
        options.new_window_opts.range.0 = 0.1;
        assert!(options.verify().is_err());
    }

    /// Verifies that scheduler options with a gap in the windows are invalid.
    #[test]
    fn scheduler_options_gap_in_windows() {
        let mut options = SchedulerOptions::default();
        options.new_window_opts.range.1 -= 0.1;
        assert!(options.verify().is_err());

        let mut options = SchedulerOptions::default();
        options.target_window_opts.range.1 -= 0.1;
        assert!(options.verify().is_err());

        let mut options = SchedulerOptions::default();
        options.current_window_opts.range.1 -= 0.1;
        assert!(options.verify().is_err());

        let mut options = SchedulerOptions::default();
        options.easy_window_opts.range.1 -= 0.1;
        assert!(options.verify().is_err());
    }

    /// Verifies that scheduler options with a percentage sum other than 1 are invalid.
    #[test]
    fn scheduler_options_invalid_percentage_sum() {
        let mut options = SchedulerOptions::default();
        options.target_window_opts.percentage -= 0.1;
        assert!(options.verify().is_err());
    }

    /// Verifies scheduler options with invalid passing score V2 settings are rejected.
    #[test]
    fn scheduler_options_invalid_passing_score() {
        let mut options = SchedulerOptions::default();
        options.passing_score.min_fraction = -0.1;
        assert!(options.verify().is_err());
    }

    /// Verifies that valid passing score V2 options are recognized as such.
    #[test]
    fn verify_passing_score_options() {
        let options = PassingScoreOptions::default();
        assert!(options.verify().is_ok());

        let options = PassingScoreOptions {
            min_score: 3.75,
            min_fraction: 0.75,
            min_avg_trials: 1.0,
        };
        assert!(options.verify().is_ok());
    }

    /// Verifies that invalid passing score V2 options are recognized as such.
    #[test]
    fn verify_passing_score_options_invalid() {
        let options = PassingScoreOptions {
            min_score: -1.0,
            min_fraction: 0.2,
            min_avg_trials: 1.0,
        };
        assert!(options.verify().is_err());

        let options = PassingScoreOptions {
            min_score: 4.6,
            min_fraction: 0.2,
            min_avg_trials: 1.0,
        };
        assert!(options.verify().is_err());

        let options = PassingScoreOptions {
            min_score: 3.0,
            min_fraction: -0.1,
            min_avg_trials: 1.0,
        };
        assert!(options.verify().is_err());

        let options = PassingScoreOptions {
            min_score: 3.0,
            min_fraction: 1.1,
            min_avg_trials: 1.0,
        };
        assert!(options.verify().is_err());

        let options = PassingScoreOptions {
            min_score: 3.0,
            min_fraction: 0.2,
            min_avg_trials: -0.1,
        };
        assert!(options.verify().is_err());
    }

    /// Verifies that scheduler options with max_lessons_in_progress set to 0 fail verification.
    #[test]
    fn verify_scheduler_options_zero_max_lessons() {
        let options = SchedulerOptions {
            max_lessons_in_progress: 0,
            ..Default::default()
        };
        assert!(options.verify().is_err());
    }

    /// Verifies that the default exercise type is Procedural. Written to satisfy code coverage.
    #[test]
    fn default_exercise_type() {
        let exercise_type = ExerciseType::default();
        assert_eq!(exercise_type, ExerciseType::Procedural);
    }

    /// Verifies the clone method for the `RepositoryMetadata` struct. Written to satisfy code
    /// coverage.
    #[test]
    fn repository_metadata_clone() {
        let metadata = RepositoryMetadata {
            id: "id".to_string(),
            url: "url".to_string(),
        };
        assert_eq!(metadata, metadata.clone());
    }

    /// Verifies the clone method for the `UserPreferences` struct. Written to satisfy code
    /// coverage.
    #[test]
    fn user_preferences_clone() {
        let preferences = UserPreferences {
            transcription: Some(TranscriptionPreferences {
                instruments: vec![],
                download_path: Some("/a/b/c".to_owned()),
                download_path_alias: Some("alias".to_owned()),
            }),
            scheduler: Some(SchedulerPreferences {
                batch_size: Some(10),
            }),
            ignored_paths: vec!["courses/".to_owned()],
        };
        assert_eq!(preferences, preferences.clone());
    }

    /// Verifies the clone method for the `ExerciseTrial` struct. Written to satisfy code coverage.
    #[test]
    fn exercise_trial_clone() {
        let trial = ExerciseTrial {
            exercise_id: Ustr::from("exercise"),
            score: 5.0,
            timestamp: 1,
        };
        assert_eq!(trial, trial.clone());
    }

    /// Verifies the clone method for the `UnitReward` struct. Written to satisfy code coverage.
    #[test]
    fn unit_reward_clone() {
        let reward = UnitReward {
            unit_id: Ustr::from("unit"),
            timestamp: 1,
            value: 1.0,
            weight: 1.0,
        };
        assert_eq!(reward, reward.clone());
    }

    /// Returns an aural training asset whose paths are all relative to the course root.
    fn full_aural_training_asset() -> AuralTrainingAsset {
        AuralTrainingAsset {
            lesson_type: AuralTrainingLessonType::Reading,
            audio_path: "media/audio.mp3".to_string(),
            score_path: "media/score.png".to_string(),
            do_based_minor_path: Some("media/do.png".to_string()),
            la_based_minor_path: Some("media/la.png".to_string()),
            fixed_do_path: Some("media/fixed.png".to_string()),
            takadimi_path: None,
            target_path: Some("media/target.mp3".to_string()),
            backing_path: Some("media/backing.mp3".to_string()),
        }
    }

    /// Verifies that all required and optional aural training paths are normalized and verified.
    #[test]
    fn aural_training_asset_paths() -> Result<()> {
        let temp_dir = tempfile::tempdir()?;
        let course_dir = temp_dir.path().join("course");
        let media_dir = course_dir.join("media");
        std::fs::create_dir_all(&media_dir)?;
        for file in [
            "audio.mp3",
            "score.png",
            "do.png",
            "la.png",
            "fixed.png",
            "target.mp3",
            "backing.mp3",
        ] {
            std::fs::write(media_dir.join(file), "contents")?;
        }

        let library_root = VfsPath::new(vfs::PhysicalFS::new(temp_dir.path()));
        let course_root = library_root.join("course")?;
        let asset = ExerciseAsset::AuralTrainingAsset(full_aural_training_asset());
        let normalized = asset.normalize_paths(&library_root, &course_root)?;
        let ExerciseAsset::AuralTrainingAsset(normalized_asset) = &normalized else {
            panic!("expected an aural training asset");
        };
        assert_eq!(normalized_asset.audio_path, "course/media/audio.mp3");
        assert_eq!(normalized_asset.score_path, "course/media/score.png");
        assert_eq!(
            normalized_asset.do_based_minor_path.as_deref(),
            Some("course/media/do.png")
        );
        assert_eq!(
            normalized_asset.la_based_minor_path.as_deref(),
            Some("course/media/la.png")
        );
        assert_eq!(
            normalized_asset.fixed_do_path.as_deref(),
            Some("course/media/fixed.png")
        );
        assert_eq!(normalized_asset.takadimi_path, None);
        assert_eq!(
            normalized_asset.target_path.as_deref(),
            Some("course/media/target.mp3")
        );
        assert_eq!(
            normalized_asset.backing_path.as_deref(),
            Some("course/media/backing.mp3")
        );
        assert!(normalized.verify_paths(&library_root)?);

        // A missing optional file makes the asset invalid.
        std::fs::remove_file(media_dir.join("fixed.png"))?;
        assert!(!normalized.verify_paths(&library_root)?);
        Ok(())
    }

    /// Verifies that normalization rejects an escaping aural training asset path.
    #[test]
    fn aural_training_asset_rejects_escaping_path() -> Result<()> {
        let root = VfsPath::new(vfs::MemoryFS::new());
        let library_root = root.join("library")?;
        let course_root = library_root.join("course")?;
        let mut asset = full_aural_training_asset();
        asset.fixed_do_path = Some("../../outside".to_string());
        assert!(
            ExerciseAsset::AuralTrainingAsset(asset)
                .normalize_paths(&library_root, &course_root)
                .is_err()
        );
        Ok(())
    }

    /// Verifies serializing an aural training asset and deserializing one without optional fields.
    #[test]
    fn aural_training_asset_without_optional_fields() -> Result<()> {
        let asset = full_aural_training_asset();
        let serialized = serde_json::to_string(&asset)?;
        let deserialized: AuralTrainingAsset = serde_json::from_str(&serialized)?;
        assert_eq!(deserialized, asset);

        let inline: AuralTrainingAsset = serde_json::from_str(
            r#"{"lesson_type":"Reading","audio_path":"audio.mp3","score_path":"score.png"}"#,
        )?;
        assert_eq!(inline.lesson_type, AuralTrainingLessonType::Reading);
        assert_eq!(inline.audio_path, "audio.mp3");
        assert_eq!(inline.score_path, "score.png");
        assert_eq!(inline.do_based_minor_path, None);
        assert_eq!(inline.la_based_minor_path, None);
        assert_eq!(inline.fixed_do_path, None);
        assert_eq!(inline.takadimi_path, None);
        assert_eq!(inline.target_path, None);
        assert_eq!(inline.backing_path, None);
        Ok(())
    }
}
