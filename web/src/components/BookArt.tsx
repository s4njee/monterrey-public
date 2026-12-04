import type { BookSummary } from '../api'
import { BookCover } from './BookCover'

export function BookArt({ book, size }: { book: BookSummary; size: 'grid' | 'card' | 'hero' }) {
  return (
    <BookCover
      key={book.cover?.medium ?? book.id}
      title={book.title}
      author={book.authors[0]}
      src={size === 'grid' ? book.cover?.small : book.cover?.medium}
      size={size}
    />
  )
}
