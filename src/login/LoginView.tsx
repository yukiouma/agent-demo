import * as React from 'react';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Paper from '@mui/material/Paper';
import Stack from '@mui/material/Stack';
import TextField from '@mui/material/TextField';
import Typography from '@mui/material/Typography';

import { login } from '../tauri/commands';
import type { User } from '../tauri/commands';

interface LoginViewProps {
  onLogin: (user: User) => void;
}

export default function LoginView({ onLogin }: LoginViewProps) {
  const [username, setUsername] = React.useState('demo');
  const [password, setPassword] = React.useState('000000');
  const [error, setError] = React.useState<string | null>(null);
  const [busy, setBusy] = React.useState(false);

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError(null);

    try {
      const user = await login(username, password);
      onLogin(user);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Box
      sx={{
        minHeight: '100vh',
        display: 'grid',
        placeItems: 'center',
        bgcolor: 'background.default',
      }}
    >
      <Paper sx={{ p: 4, width: 360 }}>
        <form onSubmit={submit}>
          <Stack spacing={2}>
            <Typography variant="h6">Sign in</Typography>

            <TextField
              label="Username"
              size="small"
              autoFocus
              value={username}
              onChange={(event) => setUsername(event.target.value)}
            />

            <TextField
              label="Password"
              size="small"
              type="password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />

            {error ? (
              <Typography variant="body2" color="error">
                {error}
              </Typography>
            ) : null}

            <Button type="submit" variant="contained" disabled={busy}>
              {busy ? 'Signing in…' : 'Sign in'}
            </Button>

            <Typography variant="caption" color="text.secondary">
              The demo account is “demo” with the password “000000”.
            </Typography>
          </Stack>
        </form>
      </Paper>
    </Box>
  );
}
