import { createContext } from 'react'
import type { Notice } from './inbox'

export type InboxState = {
  items: Notice[]
  loading: boolean
  error: string
  expired: boolean
  endSession: () => void
  retry: () => void
  markRead: (id: string) => Promise<void>
  markingRead: boolean
  readError: string
}

export const InboxContext = createContext<InboxState | null>(null)
