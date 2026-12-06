import { ComponentFixture, TestBed } from '@angular/core/testing';
import { RouterTestingModule } from '@angular/router/testing';
import { FormsModule } from '@angular/forms';
import { NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { SetupComponent } from './setup.component';
import { LoadingComponent } from '../loading/loading.component';
import { SourceNameExistsValidator } from './validators/source-name-exists-validator.directive';
import { NotEmptyValidatorDirective } from './validators/not-empty-validator.directive';
import '../testing/tauri-stub';

describe('SetupComponent', () => {
  let component: SetupComponent;
  let fixture: ComponentFixture<SetupComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        RouterTestingModule,
        FormsModule,
        NgbTooltipModule,
        NgbModalModule,
        // MemoryService/ErrorService dépendent de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [
        SetupComponent,
        LoadingComponent,
        SourceNameExistsValidator,
        NotEmptyValidatorDirective,
      ],
    })
      .compileComponents();

    fixture = TestBed.createComponent(SetupComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
