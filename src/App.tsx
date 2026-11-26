import * as React from 'react';

import ChatView from './chat/ChatView';
import LoginView from './login/LoginView';
import { logout } from './tauri/commands';
import type { User } from './tauri/commands';

export default function App() {
  const [user, setUser] = React.useState<User | null>(null);

  if (!user) {
    return <LoginView onLogin={setUser} />;
  }

  return (
    <ChatView
      user={user}
      onLogout={() => {
        void logout();
        setUser(null);
      }}
    />
  );
}
