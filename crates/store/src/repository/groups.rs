use super::*;

impl Repository {
    pub async fn list_groups(&self) -> anyhow::Result<Vec<Group>> {
        use entities::group;

        group::Entity::find()
            .order_by_asc(group::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(Group::try_from)
            .collect()
    }

    pub async fn get_group(&self, group_id: &str) -> anyhow::Result<Option<Group>> {
        use entities::group;

        group::Entity::find_by_id(group_id)
            .one(&self.db)
            .await?
            .map(Group::try_from)
            .transpose()
    }
}
