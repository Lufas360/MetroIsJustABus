import { createContext, useContext } from 'react'
import type { AccountProfile } from '../api/types'

export type AuthState = { status: 'anonymous' } | { status: 'restoring' } | { status: 'unavailable' } | { status: 'authenticated'; user: AccountProfile; token: string }
export interface AuthContextValue {
  state: AuthState
  busy: boolean
  error: string | null
  blockedUntil: number
  login(email: string, password: string): Promise<boolean>
  logout(): void
  retry(): void
  clearError(): void
}
export const AuthContext = createContext<AuthContextValue | null>(null)
export function useAuth() {
  const value = useContext(AuthContext)
  if (!value) throw new Error('AuthProvider is required')
  return value
}
