import { inject } from '@angular/core';
import { CanActivateFn, Router } from '@angular/router';
import { AuthStore } from '../auth/auth.store';

export const adminGuard: CanActivateFn = (_route, state) => {
  const auth = inject(AuthStore);
  const router = inject(Router);

  if (!auth.isAuthenticated()) {
    return router.createUrlTree(['/login'], {
      queryParams: state.url ? { returnUrl: state.url } : undefined,
    });
  }

  if (auth.isAdmin()) {
    return true;
  }

  return router.createUrlTree(['/forbidden']);
};
