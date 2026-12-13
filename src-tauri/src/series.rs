//! Où en est l'utilisateur dans une série : épisode à reprendre ou à lancer.
//!
//! Logique pure (sans SQL), partagée par la fiche série (`get_series_episodes`)
//! et la rangée Continue Watching de l'accueil.

use std::collections::HashMap;

use crate::mpv::FINISHED_RATIO;
use crate::sql::MIN_CONTINUE_SEC;
use crate::types::{EpisodeProgress, SeriesNext};

/// Activité d'un épisode : la plus récente de sa progression et de son
/// `last_watched` (posé au lancement de la lecture).
fn activity(progress: &EpisodeProgress) -> i64 {
    progress
        .updated_at
        .unwrap_or(0)
        .max(progress.last_watched.unwrap_or(0))
}

enum EpisodeState {
    /// Commencé depuis au moins `MIN_CONTINUE_SEC`, pas terminé.
    InProgress(f64),
    /// Lancé, mais à peine (moins de `MIN_CONTINUE_SEC`).
    BarelyStarted,
    Finished,
}

fn episode_state(progress: &EpisodeProgress) -> EpisodeState {
    match (progress.position_sec, progress.duration_sec) {
        (Some(position), Some(duration)) if duration > 0.0 => {
            if position >= duration * FINISHED_RATIO {
                EpisodeState::Finished
            } else if position >= MIN_CONTINUE_SEC {
                EpisodeState::InProgress(position)
            } else {
                EpisodeState::BarelyStarted
            }
        }
        // Ligne posée au lancement (durée encore inconnue) : à peine commencé.
        (Some(_), _) => EpisodeState::BarelyStarted,
        // `last_watched` sans progression : épisode vu avant le suivi des
        // épisodes. On le considère terminé.
        (None, _) => EpisodeState::Finished,
    }
}

/// Épisode suivant à proposer. `episodes` : ids dans l'ordre de visionnage
/// (saisons puis épisodes, comme `sql::get_series_episodes`).
///
/// - rien de vu : premier épisode ;
/// - dernier épisode actif en cours : le reprendre à sa position ;
/// - à peine commencé : le relancer depuis le début ;
/// - terminé : l'épisode suivant, ou série terminée (`finished`) s'il n'y en a pas.
pub fn next_episode(episodes: &[i64], progress: &[EpisodeProgress]) -> SeriesNext {
    let by_id: HashMap<i64, &EpisodeProgress> =
        progress.iter().map(|p| (p.channel_id, p)).collect();
    let latest = episodes
        .iter()
        .enumerate()
        .filter_map(|(index, id)| by_id.get(id).map(|p| (index, *p)))
        .max_by_key(|(_, p)| activity(p));
    let Some((index, latest)) = latest else {
        return SeriesNext {
            channel_id: episodes.first().copied(),
            ..Default::default()
        };
    };
    // Plusieurs épisodes vus : la série est commencée même si le dernier ne
    // l'est qu'à peine (sinon, comme pour un film, il faut une vraie lecture).
    let others_watched = by_id.len() > 1;
    let last_activity = Some(activity(latest));
    match episode_state(latest) {
        EpisodeState::InProgress(position) => SeriesNext {
            channel_id: Some(latest.channel_id),
            position_sec: Some(position),
            ratio: latest
                .duration_sec
                .filter(|d| *d > 0.0)
                .map(|d| position / d),
            started: true,
            finished: false,
            last_activity,
        },
        EpisodeState::BarelyStarted => SeriesNext {
            channel_id: Some(latest.channel_id),
            started: others_watched,
            last_activity,
            ..Default::default()
        },
        EpisodeState::Finished => match episodes.get(index + 1) {
            Some(next) => SeriesNext {
                channel_id: Some(*next),
                started: true,
                last_activity,
                ..Default::default()
            },
            None => SeriesNext {
                channel_id: episodes.first().copied(),
                started: true,
                finished: true,
                last_activity,
                ..Default::default()
            },
        },
    }
}

/// Libellé court « S1 · E3 » (« E3 » pour la saison « Uncategorized »).
pub fn episode_label(season_number: i64, episode_num: Option<i64>, index: usize) -> String {
    let episode = episode_num.unwrap_or(index as i64 + 1);
    if season_number < 0 {
        format!("E{episode}")
    } else {
        format!("S{season_number} · E{episode}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(id: i64, position: Option<f64>, duration: Option<f64>, at: i64) -> EpisodeProgress {
        EpisodeProgress {
            channel_id: id,
            position_sec: position,
            duration_sec: duration,
            updated_at: position.map(|_| at),
            last_watched: Some(at),
        }
    }

    const EPISODES: [i64; 3] = [10, 11, 12];

    #[test]
    fn nothing_watched_starts_at_the_first_episode() {
        let next = next_episode(&EPISODES, &[]);
        assert_eq!(next.channel_id, Some(10));
        assert!(!next.started && !next.finished);
    }

    #[test]
    fn resumes_the_episode_in_progress() {
        let next = next_episode(
            &EPISODES,
            &[progress(10, Some(3000.0), Some(3000.0), 1), progress(11, Some(600.0), Some(3000.0), 2)],
        );
        assert_eq!(next.channel_id, Some(11));
        assert_eq!(next.position_sec, Some(600.0));
        assert_eq!(next.ratio, Some(0.2));
        assert!(next.started);
    }

    #[test]
    fn finished_episode_moves_to_the_next_one() {
        // E2 terminé plus récemment que E1 en cours : on passe à E3.
        let next = next_episode(
            &EPISODES,
            &[progress(10, Some(600.0), Some(3000.0), 1), progress(11, Some(3000.0), Some(3000.0), 2)],
        );
        assert_eq!(next.channel_id, Some(12));
        assert_eq!(next.position_sec, None);
        assert!(next.started && !next.finished);
    }

    #[test]
    fn last_episode_finished_means_series_finished() {
        let next = next_episode(&EPISODES, &[progress(12, Some(2990.0), Some(3000.0), 5)]);
        assert!(next.finished);
        assert_eq!(next.channel_id, Some(10));
    }

    #[test]
    fn barely_started_single_episode_is_not_started() {
        let next = next_episode(&EPISODES, &[progress(10, Some(20.0), Some(3000.0), 1)]);
        assert_eq!(next.channel_id, Some(10));
        assert_eq!(next.position_sec, None);
        assert!(!next.started);
    }

    #[test]
    fn episode_seen_before_tracking_counts_as_watched() {
        let next = next_episode(&EPISODES, &[progress(10, None, None, 1)]);
        assert_eq!(next.channel_id, Some(11));
        assert!(next.started);
    }

    #[test]
    fn labels() {
        assert_eq!(episode_label(1, Some(3), 0), "S1 · E3");
        assert_eq!(episode_label(-9999, None, 4), "E5");
    }
}
