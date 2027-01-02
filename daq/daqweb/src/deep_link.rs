/// Shareable viewer location encoded in URL query parameters (`?day=...&start=...&end=...&playhead=...`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeepLink {
    pub day: Option<String>,
    pub start_utc_ms: Option<i64>,
    pub end_utc_ms: Option<i64>,
    pub playhead_utc_ms: Option<i64>,
}

impl DeepLink {
    pub fn from_query(search: &str) -> Self {
        let query = search.strip_prefix('?').unwrap_or(search);
        let mut link = Self::default();
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "day" if !value.trim().is_empty() => link.day = Some(value.into_owned()),
                "start" => link.start_utc_ms = value.parse::<i64>().ok(),
                "end" => link.end_utc_ms = value.parse::<i64>().ok(),
                "playhead" => link.playhead_utc_ms = value.parse::<i64>().ok(),
                _ => {}
            }
        }
        link
    }

    pub fn from_viewer(viewer: &daqviewer::model::ViewerModel) -> Self {
        let has_range = viewer.timeline.end_utc_ms > viewer.timeline.start_utc_ms;
        Self {
            day: viewer.active_day.clone(),
            start_utc_ms: has_range.then_some(viewer.timeline.start_utc_ms),
            end_utc_ms: has_range.then_some(viewer.timeline.end_utc_ms),
            playhead_utc_ms: has_range.then_some(viewer.timeline.playhead_utc_ms),
        }
    }

    pub fn to_query(&self) -> String {
        let mut pairs = url::form_urlencoded::Serializer::new(String::new());
        if let Some(day) = &self.day
            && !day.is_empty()
        {
            pairs.append_pair("day", day);
        }
        if let (Some(start), Some(end)) = (self.start_utc_ms, self.end_utc_ms)
            && end > start
        {
            pairs.append_pair("start", &start.to_string());
            pairs.append_pair("end", &end.to_string());
            if let Some(playhead) = self.playhead_utc_ms {
                pairs.append_pair("playhead", &playhead.clamp(start, end).to_string());
            }
        }
        let encoded = pairs.finish();
        if encoded.is_empty() {
            String::new()
        } else {
            format!("?{encoded}")
        }
    }

    pub fn build_relative_url(&self, pathname: &str) -> String {
        let path = if pathname.is_empty() { "/" } else { pathname };
        format!("{path}{}", self.to_query())
    }

    pub fn build_share_url(&self, origin: &str, pathname: &str) -> String {
        let trimmed_origin = origin.trim().trim_end_matches('/');
        format!("{trimmed_origin}{}", self.build_relative_url(pathname))
    }

    pub fn apply_to(
        &self,
        viewer: &mut daqviewer::model::ViewerModel,
        effects: &mut Vec<daqviewer::effect::Effect>,
    ) {
        if let Some(day) = &self.day {
            viewer.apply(daqviewer::action::Action::SelectDay(day.clone()), effects);
        }
        if let (Some(start_utc_ms), Some(end_utc_ms)) = (self.start_utc_ms, self.end_utc_ms)
            && end_utc_ms > start_utc_ms
        {
            viewer.apply(
                daqviewer::action::Action::SetViewport {
                    start_utc_ms,
                    end_utc_ms,
                },
                effects,
            );
            if let Some(playhead_utc_ms) = self.playhead_utc_ms {
                viewer.apply(
                    daqviewer::action::Action::SetPlayhead(playhead_utc_ms),
                    effects,
                );
            }
        }
    }
}
