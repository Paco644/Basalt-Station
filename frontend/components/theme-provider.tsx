"use client";

import * as React from "react";
import { ThemeProvider as NextThemesProvider } from "next-themes";

// Keep the dark default, but allow the existing light tokens and a user
// selected theme to take effect through next-themes.
export function ThemeProvider({
  children,
  ...props
}: React.ComponentProps<typeof NextThemesProvider>) {
  return (
    <NextThemesProvider
      attribute="class"
      defaultTheme="dark"
      enableSystem={false}
      disableTransitionOnChange
      {...props}
    >
      {children}
    </NextThemesProvider>
  );
}
