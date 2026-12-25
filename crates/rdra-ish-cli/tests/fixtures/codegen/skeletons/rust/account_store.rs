use super::db::{DbError, Tx};
use crate::domain::{Account, AccountId, AccountStore};

impl AccountStore for Tx<'_> {
    fn load_account(&mut self, id: &AccountId) -> Result<Option<Account>, DbError> {
        Ok((self.data.accounts.iter()).find(|r| r.id == *id).cloned())
    }

    fn all_account(&mut self) -> Result<Vec<Account>, DbError> {
        Ok(self.data.accounts.clone())
    }

    fn insert_account(&mut self, row: &Account) -> Result<bool, DbError> {
        let free = self.load_account(&row.id)?.is_none();
        if free {
            self.data.accounts.push(row.clone());
        }
        Ok(free)
    }
}
